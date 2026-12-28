//! `EnterPlanMode` — enter read-only planning mode (spec 0021e).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolAccesses, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

pub const DESCRIPTION: &str = "Use this tool proactively when you're about to start a non-trivial implementation task. \
Getting user sign-off on your approach via ExitPlanMode before writing code prevents wasted effort.\n\n\
Use it when ANY of these conditions apply:\n\
1. New Feature Implementation\n\
2. Multiple Valid Approaches\n\
3. Code Modifications\n\
4. Architectural Decisions\n\
5. Multi-File Changes (more than 2-3 files)\n\
6. Unclear Requirements\n\
7. User Preferences Matter\n\n\
When NOT to use:\n\
- Single-line or few-line fixes (typos, obvious bugs, small tweaks)\n\
- User gave very specific, detailed instructions\n\
- Pure research/exploration tasks\n\n\
Once you are in plan mode, a reminder walks you through the workflow (explore, design, write the plan file, ExitPlanMode) \
and enforces read-only access. EnterPlanMode enters plan mode without an approval prompt in all permission modes.";

pub const ALREADY_ACTIVE: &str =
    "Plan mode is already active. Use ExitPlanMode when the plan is ready.";

pub fn entered_message(plan_path: Option<&str>) -> String {
    match plan_path {
        None => [
            "Plan mode is now active. Your workflow:",
            "",
            "1. Use read-only tools (Read, Grep, Glob) to investigate the codebase. Use Bash only when needed.",
            "2. Design a concrete, step-by-step plan.",
            "3. Wait for the host to provide a plan file path before calling ExitPlanMode.",
            "",
            "Do NOT use Write or Edit while plan mode is active in this host; no plan file path is available.",
            "Use Bash only when needed; Bash follows the normal permission mode and rules.",
        ]
        .join("\n"),
        Some(path) => {
            let body = format!(
                "Plan mode is now active. Your workflow:\n\nPlan file: {path}\n\n\
                 1. Use read-only tools (Read, Grep, Glob) to investigate the codebase. Use Bash only when needed.\n\
                 2. Design a concrete, step-by-step plan.\n\
                 3. Write the plan to the plan file with Write or Edit.\n\
                 4. When the plan is ready, call ExitPlanMode for user approval.\n\n\
                 Do NOT edit files other than the plan file while plan mode is active.\n\
                 Use Bash only when needed; Bash follows the normal permission mode and rules."
            );
            body
        }
    }
}

pub struct EnterPlanModeTool {
    meta: ToolMeta,
}

impl EnterPlanModeTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "EnterPlanMode",
            DESCRIPTION,
            json!({"type": "object", "properties": {}}),
        );
        meta.aliases = vec!["enter_plan_mode".into()];
        meta.side_effect = SideEffect::Session;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(EnterPlanModeTool::new()));
}

#[async_trait]
impl Tool for EnterPlanModeTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, _args: &Value) -> ToolAccesses {
        Vec::new()
    }

    async fn execute(&self, _args: Value, ctx: &ToolContext) -> ToolResult {
        let active = ctx
            .facts
            .get("plan_mode")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if active {
            return ToolResult::err(ALREADY_ACTIVE);
        }
        let plan_file = ctx
            .facts
            .get("plan_file")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        if let Some(path) = &plan_file
            && let Some(parent) = std::path::Path::new(path).parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            return ToolResult::err(format!("Failed to enter plan mode: {e}"));
        }
        let mut result = ToolResult::ok(entered_message(plan_file.as_deref()));
        result.metadata = Some(json!({"plan_mode": true, "plan_file": plan_file}));
        result
    }
}
