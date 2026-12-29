//! `Write` — create, overwrite or append a file with read-before-write guards.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

pub struct WriteTool {
    meta: ToolMeta,
}

impl WriteTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "Write",
            "Create, append to, or completely overwrite a file (parent directories are created). \
             Existing files must have been read earlier in this session and must not have changed \
             on disk since that read; new files are exempt.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "File path (relative to cwd or absolute)"},
                    "content": {"type": "string", "description": "Raw full content to write exactly as provided (no line-number prefixes)"},
                    "mode": {"type": "string", "enum": ["overwrite", "append"], "description": "Write mode. Defaults to overwrite. append adds content at EOF exactly as provided and does not add a newline."}
                },
                "required": ["path", "content"]
            }),
        );
        meta.aliases = vec!["write".into(), "write_file".into()];
        meta.side_effect = crate::contract::SideEffect::Workspace;
        meta.destructive = true;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(WriteTool::new()));
}

#[async_trait]
impl Tool for WriteTool {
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
        let Some(content) = args.get("content").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'content'");
        };
        let mode = match args.get("mode").and_then(|v| v.as_str()) {
            None | Some("overwrite") => "overwrite",
            Some("append") => "append",
            Some(other) => {
                return ToolResult::err(format!(
                    "mode must be 'overwrite' or 'append', got '{other}'"
                ));
            }
        };
        let path = match ctx.guard_path(raw) {
            Ok(p) => p,
            Err(e) => return ToolResult::err(e),
        };
        if ctx.path_policy.is_none()
            && let Some(refusal) = crate::sensitive::sensitive_refusal(raw, &path)
        {
            return ToolResult::err(refusal);
        }
        if path.exists() {
            if !path.is_file() {
                return ToolResult::err(format!("\"{raw}\" is not a file."));
            }
            if let Err(msg) = ctx.file_cache.verify(&path, true) {
                return ToolResult::err(msg);
            }
        }
        if let Some(parent) = path.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            return ToolResult::err(format!("cannot create {}: {e}", parent.display()));
        }
        if let Err(error) = ctx.record_history_before(&path) {
            return ToolResult::err(error);
        }
        let bytes = content.as_bytes();
        let written = if mode == "append" {
            use std::io::Write;
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .and_then(|mut file| file.write_all(bytes))
        } else {
            std::fs::write(&path, bytes)
        };
        if let Err(e) = written {
            return ToolResult::err(format!("cannot write {}: {e}", path.display()));
        }
        ctx.file_cache.record(&path);
        let verb = if mode == "append" {
            "Appended"
        } else {
            "Wrote"
        };
        crate::hints::append_hints(
            ToolResult::ok(format!("{verb} {} bytes to {raw}", bytes.len())),
            ctx,
            &path,
        )
    }
}
