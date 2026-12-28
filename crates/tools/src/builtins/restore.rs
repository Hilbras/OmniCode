//! `RestoreFile` — restore a file from a previous content blob (undo helper).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{
    SideEffect, Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult,
};
use crate::registry::Registry;

pub struct RestoreTool {
    meta: ToolMeta,
}

impl RestoreTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "RestoreFile",
            "Restore a file to previously saved content (pass the exact content to write back).",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "content": {"type": "string"}
                },
                "required": ["path", "content"]
            }),
        );
        meta.aliases = vec!["restore_file".into()];
        meta.side_effect = SideEffect::Workspace;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(RestoreTool::new()));
}

#[async_trait]
impl Tool for RestoreTool {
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
        let Some(rel) = args.get("path").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'path'");
        };
        let Some(content) = args.get("content").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'content'");
        };
        let path = match ctx.guard_path(rel) {
            Ok(p) => p,
            Err(e) => return ToolResult::err(e),
        };
        if let Some(parent) = path.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            return ToolResult::err(format!("cannot create {}: {e}", parent.display()));
        }
        match std::fs::write(&path, content) {
            Ok(()) => ToolResult::ok(format!("restored {}", path.display())),
            Err(e) => ToolResult::err(format!("cannot restore {}: {e}", path.display())),
        }
    }
}
