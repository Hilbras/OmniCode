//! Automation pause/resume/delete tools (split from `automation.rs`).

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

use super::automation::{port, valid_id, view_json};

const PAUSE_DESCRIPTION: &str =
    "Pause an automation; it keeps its settings and does not run until resumed. Requires approval.";
const RESUME_DESCRIPTION: &str = "Resume a paused automation. A missed `at` runs once; repeating timers resume at their next slot. Requires approval.";
const DELETE_DESCRIPTION: &str = "Delete an automation permanently. Requires approval.";

struct AutomationControlTool {
    operation: ControlOp,
    meta: ToolMeta,
}

#[derive(Clone, Copy)]
enum ControlOp {
    Pause,
    Resume,
    Delete,
}

impl AutomationControlTool {
    fn new(name: &'static str, description: &'static str, operation: ControlOp) -> Self {
        let mut meta = ToolMeta::new(
            name,
            description,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "id": {"type": "string", "description": "Automation id (aut_*)."}
                },
                "required": ["id"]
            }),
        );
        meta.aliases = vec![name.to_ascii_lowercase()];
        meta.read_only = false;
        meta.destructive = matches!(operation, ControlOp::Delete);
        meta.concurrent_safe = false;
        meta.side_effect = SideEffect::External;
        Self { operation, meta }
    }
}

#[async_trait]
impl Tool for AutomationControlTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(id) = args.get("id").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'id'");
        };
        let id = id.trim();
        if !valid_id(id) {
            return ToolResult::err(format!(
                "Invalid automation id {id:?} — must be an aut_* id returned by AutomationCreate / AutomationList."
            ));
        }
        let port = match port(ctx) {
            Ok(port) => port,
            Err(message) => return ToolResult::err(message),
        };
        match self.operation {
            ControlOp::Pause => match port.pause(id) {
                Ok(view) => ToolResult::ok(format!("Paused automation {}.", view.id))
                    .with_output(view_json(&view)),
                Err(message) => ToolResult::err(message),
            },
            ControlOp::Resume => match port.resume(id) {
                Ok(view) => ToolResult::ok(format!("Resumed automation {}.", view.id))
                    .with_output(view_json(&view)),
                Err(message) => ToolResult::err(message),
            },
            ControlOp::Delete => match port.delete(id) {
                Ok(true) => ToolResult::ok(format!("Deleted automation {id}."))
                    .with_output(json!({"id": id, "deleted": true})),
                Ok(false) => ToolResult::err(format!("No automation with id {id}.")),
                Err(message) => ToolResult::err(message),
            },
        }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(Arc::new(AutomationControlTool::new(
        "AutomationPause",
        PAUSE_DESCRIPTION,
        ControlOp::Pause,
    )));
    registry.register(Arc::new(AutomationControlTool::new(
        "AutomationResume",
        RESUME_DESCRIPTION,
        ControlOp::Resume,
    )));
    registry.register(Arc::new(AutomationControlTool::new(
        "AutomationDelete",
        DELETE_DESCRIPTION,
        ControlOp::Delete,
    )));
}
