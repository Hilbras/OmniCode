//! `Edit` — exact string replacement with read-before-write and stale guards.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::read_encoding::decode_utf8;
use crate::contract::{Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

pub struct EditTool {
    meta: ToolMeta,
}

impl EditTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "Edit",
            "Replace an exact string in a file. Read the file before every Edit; the file must not \
             have changed on disk since that read. old_string must be unique unless replace_all is \
             true. Pure CRLF files match LF input and preserve CRLF.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "File path (relative to cwd or absolute)"},
                    "old_string": {"type": "string", "description": "Exact content to replace from the Read output view, without the line-number prefix"},
                    "new_string": {"type": "string", "description": "Replacement text in the same Read output view"},
                    "replace_all": {"type": "boolean", "description": "Replace every occurrence instead of requiring a unique match"}
                },
                "required": ["path", "old_string", "new_string"]
            }),
        );
        meta.aliases = vec!["edit".into(), "edit_file".into()];
        meta.side_effect = crate::contract::SideEffect::Workspace;
        meta.destructive = true;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(EditTool::new()));
}

#[async_trait]
impl Tool for EditTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, args: &Value) -> ToolAccesses {
        args.get("path")
            .and_then(|v| v.as_str())
            .map(|p| vec![ToolAccess::write(p)])
            .unwrap_or_default()
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(raw) = args.get("path").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'path'");
        };
        let old = args
            .get("old_string")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let new = args
            .get("new_string")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if old.is_empty() {
            return ToolResult::err("old_string must not be empty");
        }
        if old == new {
            return ToolResult::err(
                "No changes to make: old_string and new_string are exactly the same.",
            );
        }
        let replace_all = args
            .get("replace_all")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let path = match ctx.guard_path(raw) {
            Ok(p) => p,
            Err(e) => return ToolResult::err(e),
        };
        if ctx.path_policy.is_none()
            && let Some(refusal) = crate::sensitive::sensitive_refusal(raw, &path)
        {
            return ToolResult::err(refusal);
        }
        if !path.exists() {
            return ToolResult::err(format!("\"{raw}\" does not exist."));
        }
        if !path.is_file() {
            return ToolResult::err(format!("\"{raw}\" is not a file."));
        }
        if let Err(msg) = ctx.file_cache.verify(&path, true) {
            return ToolResult::err(msg);
        }
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) => return ToolResult::err(format!("cannot read {}: {e}", path.display())),
        };
        let text = match decode_utf8(raw, &bytes) {
            Ok(text) => text,
            Err(e) => return ToolResult::err(e),
        };
        let pure_crlf = is_pure_crlf(&text);
        let view = if pure_crlf {
            text.replace("\r\n", "\n")
        } else {
            text
        };
        let count = view.matches(old).count();
        if count == 0 {
            return ToolResult::err(format!(
                "old_string not found in {raw}, the file contents may be out of date. \
                 Please use the Read Tool to reload the content."
            ));
        }
        if count > 1 && !replace_all {
            return ToolResult::err(format!(
                "old_string is not unique in {raw} (found {count} occurrences). To replace every \
                 occurrence, set replace_all=true. To replace only one occurrence, include more \
                 surrounding context in old_string."
            ));
        }
        let updated_view = if replace_all {
            view.replace(old, new)
        } else {
            view.replacen(old, new, 1)
        };
        let updated = if pure_crlf {
            updated_view.replace('\n', "\r\n")
        } else {
            updated_view
        };
        if let Err(error) = ctx.record_history_before(&path) {
            return ToolResult::err(error);
        }
        if let Err(e) = std::fs::write(&path, updated.as_bytes()) {
            return ToolResult::err(format!("cannot write {}: {e}", path.display()));
        }
        ctx.file_cache.record(&path);
        crate::hints::append_hints(
            ToolResult::ok(format!(
                "replaced {count} occurrence(s) in {}",
                path.display()
            )),
            ctx,
            &path,
        )
    }
}

fn is_pure_crlf(text: &str) -> bool {
    if !text.contains("\r\n") {
        return false;
    }
    let remainder = text.replace("\r\n", "");
    !remainder.contains('\n') && !remainder.contains('\r')
}
