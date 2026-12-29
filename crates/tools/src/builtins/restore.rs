//! `RestoreFile` — restore files to their pre-turn state from session history
//! (spec 0023a). Backed by the host `HistoryPort`.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{
    SideEffect, Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult,
};
use crate::registry::Registry;

/// Refusal copy when `[experimental] file_restore` is disabled.
pub const RESTORE_DISABLED: &str =
    "RestoreFile is disabled. Enable the experimental file_restore flag to use it.";

pub struct RestoreTool {
    meta: ToolMeta,
}

impl RestoreTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "RestoreFile",
            "Restore files to their state at the start of a previous turn. Defaults to the latest \
             turn that changed files; files created in the turn are deleted. Refuses files that \
             changed after the turn unless force is true.",
            json!({
                "type": "object",
                "properties": {
                    "turn": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Turn to rewind. Defaults to the most recent turn that changed files."
                    },
                    "paths": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Files to restore (absolute or relative to cwd). Defaults to every file the turn changed."
                    },
                    "force": {
                        "type": "boolean",
                        "description": "Overwrite files that changed after the turn ended. Defaults to false."
                    }
                }
            }),
        );
        meta.aliases = vec!["restore_file".into()];
        meta.side_effect = SideEffect::Workspace;
        Self { meta }
    }
}

impl Default for RestoreTool {
    fn default() -> Self {
        Self::new()
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(RestoreTool::new()));
}

fn missing_required_or_legacy(args: &Value) -> Option<Vec<String>> {
    let array = args.get("paths").and_then(Value::as_array)?;
    Some(
        array
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .filter(|path| !path.trim().is_empty())
            .collect(),
    )
}

#[async_trait]
impl Tool for RestoreTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, args: &Value) -> ToolAccesses {
        if let Some(path) = args.get("path").and_then(Value::as_str) {
            return vec![ToolAccess::write(path)];
        }
        if let Some(paths) = missing_required_or_legacy(args)
            && !paths.is_empty()
        {
            return paths.into_iter().map(ToolAccess::write).collect();
        }
        vec![ToolAccess::All]
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        if ctx
            .facts
            .get("file_restore_enabled")
            .and_then(Value::as_bool)
            == Some(false)
        {
            return ToolResult::err(RESTORE_DISABLED);
        }
        // Legacy content-restore mode (path + content) stays supported for
        // direct callers that already hold the exact bytes.
        if let (Some(rel), Some(content)) = (
            args.get("path").and_then(Value::as_str),
            args.get("content").and_then(Value::as_str),
        ) {
            return restore_content(ctx, rel, content);
        }
        let Some(port) = &ctx.history_port else {
            return ToolResult::err("history is not available for this session");
        };
        let turn = args
            .get("turn")
            .or_else(|| args.get("turn_id"))
            .and_then(Value::as_u64);
        let paths = missing_required_or_legacy(&args).or_else(|| {
            args.get("path")
                .and_then(Value::as_str)
                .map(|path| vec![path.to_string()])
        });
        let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
        match port.restore(turn, paths, force) {
            Ok(report) => ToolResult::ok(report),
            Err(error) => ToolResult::err(error),
        }
    }
}

fn restore_content(ctx: &ToolContext, rel: &str, content: &str) -> ToolResult {
    let path = match ctx.guard_path(rel) {
        Ok(path) => path,
        Err(error) => return ToolResult::err(error),
    };
    if let Some(parent) = path.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        return ToolResult::err(format!("cannot create {}: {error}", parent.display()));
    }
    match std::fs::write(&path, content) {
        Ok(()) => ToolResult::ok(format!("restored {}", path.display())),
        Err(error) => ToolResult::err(format!("cannot restore {}: {error}", path.display())),
    }
}
