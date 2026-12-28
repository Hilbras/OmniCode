//! `ExitPlanMode` — present the plan file and exit plan mode.
//!
//! Reads the plan file path from `ctx.facts["plan_file"]` (set by the agent
//! loop while plan mode is active). In Never Ask mode (`yolo`) the exit is
//! auto-approved; other permission modes approve it through the tool
//! approval policy (old `ExitPlanModeReview`).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolAccesses, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

pub struct ExitPlanModeTool {
    meta: ToolMeta,
}

impl ExitPlanModeTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "ExitPlanMode",
            "Use this tool when you are in plan mode and have finished writing your plan to the plan file and are ready for user approval.",
            json!({
                "type": "object",
                "properties": {
                    "options": {
                        "type": "array",
                        "description": "Optional alternative approaches from the plan so the user can choose one.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "label": {"type": "string"},
                                "description": {"type": "string"}
                            },
                            "required": ["label"]
                        }
                    }
                }
            }),
        );
        meta.aliases = vec!["exit_plan_mode".into()];
        meta.side_effect = SideEffect::Workspace;
        meta.stop_turn_on_success = true;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(ExitPlanModeTool::new()));
}

#[async_trait]
impl Tool for ExitPlanModeTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, _args: &Value) -> ToolAccesses {
        Vec::new()
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let plan_mode = ctx
            .facts
            .get("plan_mode")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !plan_mode {
            return ToolResult::err(
                "ExitPlanMode can only be called while plan mode is active. Use EnterPlanMode (or /plan) first.",
            );
        }
        let path = ctx
            .facts
            .get("plan_file")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                "No plan file found. Write the plan to the current plan file first, then call ExitPlanMode."
                    .to_string()
            });
        let path = match path {
            Ok(p) => p.to_string(),
            Err(message) => return ToolResult::err(message),
        };
        let content = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => {
                return ToolResult::err(format!(
                    "No plan file found. Write your plan to {path} first, then call ExitPlanMode."
                ));
            }
        };
        if content.trim().is_empty() {
            return ToolResult::err(format!(
                "No plan file found. Write your plan to {path} first, then call ExitPlanMode."
            ));
        }
        let _ = args;
        let mut result = ToolResult::ok(format!(
            "Plan mode deactivated. All tools are now available.\nPlan saved to: {path}\n\n## Approved Plan:\n{content}"
        ));
        result.stop_turn = true;
        result
    }
}
