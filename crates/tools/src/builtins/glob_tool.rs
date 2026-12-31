//! `Glob` — find files by glob pattern with ignore rules, mtime ordering,
//! complete-path paging, spill and sensitive filtering (spec 0021b).

use async_trait::async_trait;
use serde_json::{Value, json};

use super::search_util::{SearchBudget, glob_matcher, rel_display, timeout_secs, walker};
use crate::contract::{Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult};
use crate::limits::{GLOB_DEFAULT_HEAD_LIMIT, GLOB_PAGE_CHARS, SEARCH_MAX_OUTPUT_BYTES};
use crate::registry::Registry;

pub struct GlobTool {
    meta: ToolMeta,
}

impl GlobTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "Glob",
            "Find files matching a glob pattern (e.g. '**/*.rs', brace patterns supported). \
             Respects .gitignore, .ignore and .rgignore; results are ordered by modification \
             time (newest first) and paged with offset/head_limit. Sensitive files and VCS \
             metadata are always excluded.",
            json!({
                "type": "object",
                "properties": {
                    "pattern": {"type": "string", "description": "Glob pattern to match files"},
                    "path": {"type": "string", "description": "Directory to search (default: cwd)"},
                    "offset": {"type": "integer", "description": "Matching paths to skip (default 0)"},
                    "head_limit": {"type": "integer", "description": "Maximum paths after offset (default 100; 0 = unlimited)"},
                    "include_ignored": {"type": "boolean", "description": "Also match ignored files; sensitive files and VCS metadata stay filtered (default false)"}
                },
                "required": ["pattern"]
            }),
        );
        meta.aliases = vec!["glob".into(), "glob_search".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.max_output_bytes = Some(SEARCH_MAX_OUTPUT_BYTES + 256 * 1024);
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(GlobTool::new()));
}

#[async_trait]
impl Tool for GlobTool {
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
            return ToolResult::err(format!("\"{}\" does not exist.", raw_path.unwrap_or(".")));
        }
        if !root.is_dir() {
            return ToolResult::err(format!(
                "\"{}\" is not a directory.",
                raw_path.unwrap_or(".")
            ));
        }
        let offset = match nonneg_arg(&args, "offset") {
            Ok(v) => v.unwrap_or(0),
            Err(e) => return ToolResult::err(e),
        };
        let head_limit = match nonneg_arg(&args, "head_limit") {
            Ok(v) => v.unwrap_or(GLOB_DEFAULT_HEAD_LIMIT),
            Err(e) => return ToolResult::err(e),
        };
        let include_ignored = args
            .get("include_ignored")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let matcher = match glob_matcher(pattern) {
            Ok(matcher) => matcher,
            Err(e) => return ToolResult::err(e),
        };
        let budget = SearchBudget::new();
        let mut collected: Vec<(String, std::time::SystemTime)> = Vec::new();
        let mut filtered_sensitive = 0usize;
        let mut timed_out = false;
        for entry in walker(&root, include_ignored, None) {
            if budget.expired() {
                timed_out = true;
                break;
            }
            let Ok(entry) = entry else { continue };
            // Skip symlinks: a link to a sensitive/outside file must not be
            // listed or counted under its innocuous name.
            if entry.path_is_symlink() {
                continue;
            }
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let rel = rel_display(&root, path);
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if !matcher.is_match(&rel) && !matcher.is_match(&name) {
                continue;
            }
            if crate::sensitive::is_sensitive_file(path) {
                filtered_sensitive += 1;
                continue;
            }
            if ctx.search_path_blocked(path) {
                continue;
            }
            let mtime = entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .unwrap_or(std::time::UNIX_EPOCH);
            collected.push((rel, mtime));
        }
        collected.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let total = collected.len();
        let start = offset.min(total);
        let after = &collected[start..];
        let selected: &[(String, std::time::SystemTime)] = if head_limit == 0 {
            after
        } else {
            &after[..after.len().min(head_limit)]
        };
        let candidate_paths: Vec<String> = selected.iter().map(|(rel, _)| rel.clone()).collect();
        let mut shown: Vec<String> = Vec::new();
        let mut used = 0usize;
        let mut character_limited = false;
        for path in &candidate_paths {
            let cost = path.chars().count() + 1;
            if used + cost > GLOB_PAGE_CHARS {
                character_limited = true;
                break;
            }
            used += cost;
            shown.push(path.clone());
        }
        if shown.is_empty() && !candidate_paths.is_empty() {
            return ToolResult::err(
                "Glob cannot fit a complete path and its diagnostics within the output limit. \
                 Narrow the search path or pattern.",
            );
        }
        let count = shown.len();
        let next_offset = start + count;
        let more = next_offset < total || character_limited;
        let truncated = more;

        let mut spill = None;
        if character_limited && let Some(dir) = &ctx.spill_dir {
            let full = candidate_paths.join("\n");
            match crate::spill::write_spill(&full, dir) {
                Ok(info) => spill = Some(info),
                Err(e) => {
                    return ToolResult::err(format!("failed to retain truncated output: {e}"));
                }
            }
        }

        let mut head_lines: Vec<String> = Vec::new();
        let mut footer: Vec<String> = Vec::new();
        if timed_out {
            head_lines.push(format!(
                "Glob timed out after {}s; partial results returned.",
                timeout_secs()
            ));
        }
        if count == 0 {
            if total > 0 {
                let set = if timed_out || character_limited {
                    "collected partial result set"
                } else {
                    "current result set"
                };
                head_lines.push(format!(
                    "No more matches at offset={offset} in the {set} ({total} matches)."
                ));
            } else if timed_out {
                head_lines.push("No matches collected; search incomplete.".to_string());
            } else if filtered_sensitive > 0 {
                head_lines.push(format!(
                    "No non-sensitive matches found ({filtered_sensitive} sensitive file(s) filtered)."
                ));
            } else {
                head_lines.push("(no matches)".to_string());
            }
        } else if truncated || offset > 0 || timed_out {
            let total_label = if timed_out || character_limited {
                format!("{total} collected matches (partial result set)")
            } else {
                total.to_string()
            };
            head_lines.push(format!(
                "Showing matches {}–{} of {total_label}.",
                start + 1,
                start + count
            ));
        }
        if character_limited {
            head_lines
                .push("Character limit reached; only complete paths are returned.".to_string());
        }
        if truncated {
            head_lines.push(format!(
                "Continue with the same search arguments and offset={next_offset}."
            ));
            if !character_limited {
                head_lines.push(
                    "To remove the match-count limit, omit offset and use head_limit=0."
                        .to_string(),
                );
            }
        }
        if let Some(info) = &spill {
            head_lines.push(format!("[full output saved to {}]", info.path));
        }
        if filtered_sensitive > 0 && (total > 0 || timed_out) {
            footer.push(format!("Filtered {filtered_sensitive} sensitive file(s)."));
        }
        if !truncated && !timed_out && offset == 0 && head_limit > 0 && count == head_limit {
            footer.push(format!("Found {count} matches"));
        }
        let mut lines = head_lines;
        lines.extend(shown);
        lines.extend(footer);
        let mut result = ToolResult::ok(lines.join("\n"));
        result.truncated = truncated || timed_out;
        result.spill = spill;
        result
    }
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
