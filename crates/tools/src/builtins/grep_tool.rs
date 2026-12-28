//! `Grep` — ripgrep-class search with modes, context and pagination (0021b).

use async_trait::async_trait;
use regex::RegexBuilder;
use serde_json::{Value, json};

use super::grep_output::{GrepHitFile, GrepMode, RenderOptions, render};
use super::search_util::{
    SearchBudget, display_rel, glob_matcher, line_index_for, rel_display, split_lines_with_starts,
    type_filter, walker,
};
use crate::contract::{Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult};
use crate::limits::{SEARCH_MAX_FILE_BYTES, SEARCH_MAX_OUTPUT_BYTES};
use crate::registry::Registry;

pub struct GrepTool {
    meta: ToolMeta,
}

impl GrepTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "Grep",
            "Search file contents with a regular expression. Supports file type and glob filters, \
             content/files/count output modes, context lines, multiline matching, pagination and \
             include_ignored (sensitive files are always filtered out).",
            json!({
                "type": "object",
                "properties": {
                    "pattern": {"type": "string", "description": "Regular expression to search for"},
                    "path": {"type": "string", "description": "File or directory to search (default: cwd)"},
                    "type": {"type": "string", "description": "Optional ripgrep file type filter (e.g. rs, ts, py)"},
                    "glob": {"type": "string", "description": "Optional glob filter applied to relative paths / basenames"},
                    "output_mode": {
                        "type": "string",
                        "enum": ["content", "files_with_matches", "count_matches"],
                        "description": "content shows matching lines; files_with_matches shows paths (mtime desc); count_matches shows path:count plus totals. Defaults to content."
                    },
                    "-i": {"type": "boolean", "description": "Case-insensitive search (default false)"},
                    "-n": {"type": "boolean", "description": "Prefix matching lines with line numbers in content mode (default true)"},
                    "-A": {"type": "integer", "description": "Lines of context after each match"},
                    "-B": {"type": "integer", "description": "Lines of context before each match"},
                    "-C": {"type": "integer", "description": "Lines of context before and after each match (overrides -A/-B)"},
                    "multiline": {"type": "boolean", "description": "Allow patterns to span line boundaries; dot matches newlines (default false)"},
                    "offset": {"type": "integer", "description": "Leading lines/entries to skip (default 0)"},
                    "head_limit": {"type": "integer", "description": "Maximum lines/entries after offset (default 250; 0 = unlimited)"},
                    "include_ignored": {"type": "boolean", "description": "Also search files excluded by ignore files; sensitive files and VCS metadata stay filtered (default false)"}
                },
                "required": ["pattern"]
            }),
        );
        meta.aliases = vec!["grep".into(), "grep_search".into(), "search".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.max_output_bytes = Some(SEARCH_MAX_OUTPUT_BYTES + 256 * 1024);
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(GrepTool::new()));
}

#[async_trait]
impl Tool for GrepTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, args: &Value) -> ToolAccesses {
        let root = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
        vec![ToolAccess::File {
            op: crate::contract::FileOp::Search,
            path: root.to_string(),
            recursive: true,
        }]
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(pattern) = args.get("pattern").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'pattern'");
        };
        let raw_path = args.get("path").and_then(|v| v.as_str());
        let root = match raw_path {
            Some(raw) => match ctx.guard_path(raw) {
                Ok(path) => path,
                Err(e) => return ToolResult::err(e),
            },
            None => ctx.cwd.clone(),
        };
        if !root.exists() {
            let display = raw_path.unwrap_or(".");
            return ToolResult::err(format!("\"{display}\" does not exist."));
        }
        let mode = match GrepMode::parse(args.get("output_mode").and_then(|v| v.as_str())) {
            Ok(mode) => mode,
            Err(e) => return ToolResult::err(e),
        };
        let ignore_case = bool_arg(&args, "-i")
            .or_else(|| bool_arg(&args, "ignore_case"))
            .unwrap_or(false);
        let line_numbers = bool_arg(&args, "-n").unwrap_or(true);
        let before = match nonneg_arg(&args, "-B") {
            Ok(v) => v.unwrap_or(0),
            Err(e) => return ToolResult::err(e),
        };
        let after = match nonneg_arg(&args, "-A") {
            Ok(v) => v.unwrap_or(0),
            Err(e) => return ToolResult::err(e),
        };
        let context = match nonneg_arg(&args, "-C") {
            Ok(v) => v,
            Err(e) => return ToolResult::err(e),
        };
        let (before, after) = match context {
            Some(c) => (c, c),
            None => (before, after),
        };
        let offset = match nonneg_arg(&args, "offset") {
            Ok(v) => v.unwrap_or(0),
            Err(e) => return ToolResult::err(e),
        };
        let head_limit = match nonneg_arg(&args, "head_limit") {
            Ok(v) => v,
            Err(e) => return ToolResult::err(e),
        };
        let multiline = bool_arg(&args, "multiline").unwrap_or(false);
        let include_ignored = bool_arg(&args, "include_ignored").unwrap_or(false);
        let mut builder = RegexBuilder::new(pattern);
        builder.case_insensitive(ignore_case);
        if multiline {
            builder.multi_line(true).dot_matches_new_line(true);
        }
        let regex = match builder.build() {
            Ok(regex) => regex,
            Err(e) => return ToolResult::err(format!("invalid regex: {e}")),
        };
        let types = match type_filter(args.get("type").and_then(|v| v.as_str())) {
            Ok(types) => types,
            Err(e) => return ToolResult::err(e),
        };
        let glob = match args
            .get("glob")
            .and_then(|v| v.as_str())
            .map(glob_matcher)
            .transpose()
        {
            Ok(glob) => glob,
            Err(e) => return ToolResult::err(e),
        };
        let budget = SearchBudget::new();
        let mut files: Vec<GrepHitFile> = Vec::new();
        let mut filtered: Vec<String> = Vec::new();
        let mut timed_out = false;
        let mut output_truncated = false;
        let mut rough_bytes = 0usize;
        for entry in walker(&root, include_ignored, types) {
            if budget.expired() {
                timed_out = true;
                break;
            }
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if crate::sensitive::is_sensitive_file(path) {
                if sensitive_would_match(&regex, multiline, path) {
                    filtered.push(display_rel(&ctx.cwd, &root, path));
                }
                continue;
            }
            if ctx.search_path_blocked(path) {
                continue;
            }
            let match_rel = rel_display(&root, path);
            if let Some(matcher) = &glob {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                if !matcher.is_match(&match_rel) && !matcher.is_match(&name) {
                    continue;
                }
            }
            let rel = display_rel(&ctx.cwd, &root, path);
            if entry
                .metadata()
                .ok()
                .is_some_and(|meta| meta.len() > SEARCH_MAX_FILE_BYTES)
            {
                continue;
            }
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            if bytes.contains(&0) {
                continue;
            }
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };
            let split = split_lines_with_starts(text);
            let matching: Vec<bool> = if multiline {
                multiline_marks(&regex, text, &split)
            } else {
                split.iter().map(|(_, line)| regex.is_match(line)).collect()
            };
            if !matching.iter().any(|&matched| matched) {
                continue;
            }
            let lines: Vec<String> = split.iter().map(|(_, line)| line.to_string()).collect();
            let matched_lines = matching.iter().filter(|&&m| m).count();
            rough_bytes += lines.len() * 8 + matched_lines * 80;
            files.push(GrepHitFile {
                rel,
                mtime: entry.metadata().ok().and_then(|m| m.modified().ok()),
                lines,
                matching_lines: matching,
            });
            if rough_bytes > SEARCH_MAX_OUTPUT_BYTES {
                output_truncated = true;
                break;
            }
        }
        let opts = RenderOptions {
            mode,
            offset,
            head_limit,
            before,
            after,
            line_numbers,
            filtered,
            timed_out,
            output_truncated,
        };
        render(files, &opts)
    }
}

/// Test whether a sensitive file would have matched, without ever exposing its
/// content: only the path/count is reported as filtered.
fn sensitive_would_match(regex: &regex::Regex, multiline: bool, path: &std::path::Path) -> bool {
    if std::fs::metadata(path)
        .ok()
        .is_some_and(|meta| meta.len() > SEARCH_MAX_FILE_BYTES)
    {
        return false;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    if bytes.contains(&0) {
        return false;
    }
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return false;
    };
    if multiline {
        regex.is_match(text)
    } else {
        split_lines_with_starts(text)
            .iter()
            .any(|(_, line)| regex.is_match(line))
    }
}

fn multiline_marks(regex: &regex::Regex, text: &str, split: &[(usize, &str)]) -> Vec<bool> {
    let mut marks = vec![false; split.len()];
    if split.is_empty() {
        return marks;
    }
    let starts: Vec<usize> = split.iter().map(|(start, _)| *start).collect();
    for matched in regex.find_iter(text) {
        let start = line_index_for(&starts, matched.start());
        let end_pos = if matched.end() > matched.start() {
            matched.end() - 1
        } else {
            matched.start()
        };
        let end = line_index_for(&starts, end_pos).min(split.len() - 1);
        for slot in marks.iter_mut().take(end + 1).skip(start) {
            *slot = true;
        }
    }
    marks
}

fn bool_arg(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(|v| v.as_bool())
}

fn nonneg_arg(args: &Value, key: &str) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_i64() {
            Some(n) if n >= 0 => Ok(Some(n as usize)),
            Some(_) => Err(format!("{key} must be a non-negative integer")),
            None => Err(format!("{key} must be an integer")),
        },
    }
}
