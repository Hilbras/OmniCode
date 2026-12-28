//! `Read` — bounded, line-numbered file reads with fragments and status.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::read_encoding::decode;
use super::read_page::{
    DisplayFile, READ_DEFAULT_MAX_CHARS, READ_MAX_CHARS, ReadParams, display_file, page,
};
use crate::contract::{Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult};
use crate::file_cache::FileStamp;
use crate::registry::Registry;

/// Keep Read's own budget (max 500k chars) safe from the generic output limit.
const READ_META_LIMIT: usize = READ_MAX_CHARS + 64 * 1024;

pub struct ReadTool {
    meta: ToolMeta,
}

impl ReadTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "Read",
            "Read a text file from disk. Returns line-numbered text plus a <system> status block. \
             Supports forward and tail windows, long-line fragments with Next Read arguments, \
             UTF-16 LE/BE transcoding and a character budget. Sensitive files are refused.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "File path (relative to cwd or absolute)"},
                    "line_offset": {"type": "integer", "description": "1-based starting line; negative values read from the end of the file (for example -100 reads the last 100 lines)"},
                    "column_offset": {"type": "integer", "description": "Zero-based character offset within the first line of a forward read, excluding its line-number prefix"},
                    "n_lines": {"type": "integer", "description": "Number of lines to read; omit to read toward the end of the file"},
                    "max_chars": {"type": "integer", "description": "Maximum characters returned, including line numbers and status (default 100000, max 500000)"}
                },
                "required": ["path"]
            }),
        );
        meta.aliases = vec!["read".into(), "read_file".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.max_output_bytes = Some(READ_META_LIMIT);
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(ReadTool::new()));
}

#[async_trait]
impl Tool for ReadTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, args: &Value) -> ToolAccesses {
        args.get("path")
            .and_then(|v| v.as_str())
            .map(|p| vec![ToolAccess::read(p)])
            .unwrap_or_default()
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(raw) = args.get("path").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'path'");
        };
        let params = match parse_params(&args, raw) {
            Ok(params) => params,
            Err(e) => return ToolResult::err(e),
        };
        let path = match ctx.guard_path(raw) {
            Ok(p) => p,
            Err(e) => return ToolResult::err(e),
        };
        // With a path policy present the agent loop routes sensitive paths
        // through its approval gate; standalone tool calls fail closed.
        if ctx.path_policy.is_none()
            && let Some(refusal) = crate::sensitive::sensitive_refusal(raw, &path)
        {
            return ToolResult::err(refusal);
        }
        let tail = params.line_offset < 0;
        let (bytes, mtime_ns) = match load_stable(&path, raw, tail, || {}) {
            Ok(loaded) => loaded,
            Err(error) => return error,
        };
        let decoded = match decode(&bytes, raw) {
            Ok(decoded) => decoded,
            Err(e) => return ToolResult::err(e),
        };
        let file: DisplayFile = display_file(&decoded.text);
        let result = page(&file, &params, decoded.encoding, decoded.lossy);
        if result.is_error {
            let mut out = ToolResult::err(result.output);
            out.truncated = result.truncated;
            return out;
        }
        ctx.file_cache
            .record_snapshot(&path, FileStamp::from_parts(mtime_ns, &bytes));
        let mut ok = ToolResult::ok(result.output);
        ok.truncated = result.truncated;
        crate::hints::append_hints(ok, ctx, &path)
    }
}

/// Read bytes and reject a file that changed between the metadata/read/stat
/// checks; `after_read` is a seam for exercising that check in tests.
#[allow(clippy::result_large_err)]
fn load_stable(
    path: &std::path::Path,
    raw: &str,
    tail: bool,
    after_read: impl FnOnce(),
) -> Result<(Vec<u8>, u64), ToolResult> {
    let meta_before = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ToolResult::err(format!("\"{raw}\" does not exist.")));
        }
        Err(e) => {
            return Err(ToolResult::err(format!(
                "cannot read {}: {e}",
                path.display()
            )));
        }
    };
    if !meta_before.is_file() {
        return Err(ToolResult::err(format!("\"{raw}\" is not a file.")));
    }
    let mtime_ns = mtime_of(&meta_before);
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            return Err(ToolResult::err(format!(
                "cannot read {}: {e}",
                path.display()
            )));
        }
    };
    after_read();
    let after = std::fs::metadata(path).ok();
    let changed = after
        .as_ref()
        .is_none_or(|meta| meta.len() != bytes.len() as u64 || mtime_of(meta) != mtime_ns);
    if changed {
        let suffix = if tail { " its tail" } else { "" };
        return Err(ToolResult::err(format!(
            "File changed while reading{suffix}. Retry Read with the updated file."
        )));
    }
    Ok((bytes, mtime_ns))
}

fn mtime_of(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

fn parse_params(args: &Value, raw: &str) -> Result<ReadParams, String> {
    let line_offset = match args.get("line_offset") {
        None | Some(Value::Null) => 1,
        Some(value) => value
            .as_i64()
            .ok_or_else(|| "line_offset must be an integer".to_string())?,
    };
    if line_offset == 0 {
        return Err(
            "line_offset must be non-zero (positive reads forward in 1-based lines; negative reads \
             from the end)."
                .to_string(),
        );
    }
    let column_offset = match args.get("column_offset") {
        None | Some(Value::Null) => 0,
        Some(value) => {
            let n = value
                .as_i64()
                .ok_or_else(|| "column_offset must be an integer".to_string())?;
            if n < 0 {
                return Err("column_offset must be non-negative".to_string());
            }
            if line_offset < 0 {
                return Err(
                    "column_offset is only supported for forward reads. Use a positive \
                     line_offset or the forward Next Read arguments."
                        .to_string(),
                );
            }
            n as usize
        }
    };
    let n_lines = positive_arg(args, "n_lines")?;
    let requested_max_chars = positive_arg(args, "max_chars")?;
    let max_chars = requested_max_chars
        .unwrap_or(READ_DEFAULT_MAX_CHARS)
        .min(READ_MAX_CHARS);
    Ok(ReadParams {
        path: raw.to_string(),
        line_offset,
        column_offset,
        n_lines,
        requested_max_chars,
        max_chars,
    })
}

fn positive_arg(args: &Value, key: &str) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let n = value
                .as_i64()
                .ok_or_else(|| format!("{key} must be an integer"))?;
            if n <= 0 {
                return Err(format!("{key} must be a positive integer"));
            }
            Ok(Some(n as usize))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_during_read_is_detected_and_not_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "one\n").unwrap();
        let err = load_stable(&path, "a.txt", false, || {
            std::thread::sleep(std::time::Duration::from_millis(2));
            std::fs::write(&path, "one\nchanged").unwrap();
        })
        .unwrap_err();
        assert!(err.is_error);
        assert!(
            err.content.contains("File changed while reading"),
            "{}",
            err.content
        );
        let tail = load_stable(&path, "a.txt", true, || {
            std::thread::sleep(std::time::Duration::from_millis(2));
            std::fs::write(&path, "other").unwrap();
        })
        .unwrap_err();
        assert!(tail.content.contains("its tail"), "{}", tail.content);
    }
}
