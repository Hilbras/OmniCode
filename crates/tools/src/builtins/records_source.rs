//! `SourceRecord` — line-range source excerpt record (spec 0021e).

use async_trait::async_trait;
use serde_json::{Value, json};

use super::records::{
    DEFAULT_SOURCE_EXCERPT_CHARS, DEFAULT_SOURCE_LINES, MAX_SOURCE_EXCERPT_CHARS, SOURCE_MAX_BYTES,
    optional_positive, record_result, save_record,
};
use crate::contract::{
    SideEffect, Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult,
};
use crate::registry::Registry;

pub struct SourceRecordTool {
    meta: ToolMeta,
}

impl SourceRecordTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "SourceRecord",
            "Record a line-range excerpt from a source file as a durable session record with provenance.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Source file to record an excerpt from."},
                    "start_line": {"type": "integer", "description": "1-based first line; defaults to 1."},
                    "end_line": {"type": "integer", "description": "1-based last line, inclusive."},
                    "note": {"type": "string", "description": "Optional provenance note (max 1000 chars)."},
                    "max_chars": {"type": "integer", "description": "Maximum retained excerpt chars; defaults to 24000."}
                },
                "required": ["path"]
            }),
        );
        meta.aliases = vec!["source_record".into()];
        meta.side_effect = SideEffect::Session;
        Self { meta }
    }
}

#[async_trait]
impl Tool for SourceRecordTool {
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
        let source_path = match ctx.guard_path(raw) {
            Ok(path) => path,
            Err(e) => return ToolResult::err(e),
        };
        if ctx.path_policy.is_none()
            && let Some(refusal) = crate::sensitive::sensitive_refusal(raw, &source_path)
        {
            return ToolResult::err(refusal);
        }
        let meta = match std::fs::metadata(&source_path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return ToolResult::err(format!("\"{raw}\" does not exist."));
            }
            Err(e) => return ToolResult::err(format!("cannot read {raw}: {e}")),
        };
        if !meta.is_file() {
            return ToolResult::err(format!("{raw} is not a file."));
        }
        if meta.len() > SOURCE_MAX_BYTES {
            return ToolResult::err(format!(
                "Source file is {} bytes; limit is {SOURCE_MAX_BYTES}.",
                meta.len()
            ));
        }
        let text = match std::fs::read_to_string(&source_path) {
            Ok(text) => text,
            Err(e) => return ToolResult::err(format!("cannot read {raw}: {e}")),
        };
        let start_line = match optional_positive(&args, "start_line", usize::MAX) {
            Ok(Some(v)) if v >= 1 => v,
            Ok(_) => 1,
            Err(e) => return ToolResult::err(e),
        };
        let end_line = match optional_positive(&args, "end_line", usize::MAX) {
            Ok(v) => v.filter(|v| *v >= 1),
            Err(e) => return ToolResult::err(e),
        };
        if let Some(end) = end_line
            && end < start_line
        {
            return ToolResult::err("end_line must be >= start_line.");
        }
        let note = args.get("note").and_then(|v| v.as_str());
        let max_chars = match optional_positive(&args, "max_chars", MAX_SOURCE_EXCERPT_CHARS) {
            Ok(v) => v.unwrap_or(DEFAULT_SOURCE_EXCERPT_CHARS),
            Err(e) => return ToolResult::err(e),
        };
        let lines: Vec<&str> = text.lines().collect();
        let total = lines.len();
        let (source, content) = if total == 0 {
            (
                json!({"path": source_path.display().to_string(), "startLine": 1, "endLine": 0, "totalLines": 0}),
                String::new(),
            )
        } else {
            if start_line > total {
                return ToolResult::err(format!(
                    "start_line {start_line} is past the end of the file ({total} lines)."
                ));
            }
            let end = end_line
                .unwrap_or_else(|| (start_line + DEFAULT_SOURCE_LINES - 1).min(total))
                .min(total);
            let content = lines[start_line - 1..end].join("\n");
            (
                json!({
                    "path": source_path.display().to_string(),
                    "startLine": start_line,
                    "endLine": end,
                    "totalLines": total,
                }),
                content,
            )
        };
        let saved = match save_record(
            ctx,
            "source",
            raw,
            &content,
            max_chars,
            None,
            note,
            Some(source),
        ) {
            Ok(saved) => saved,
            Err(e) => return ToolResult::err(e),
        };
        record_result(saved)
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(SourceRecordTool::new()));
}
