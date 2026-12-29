//! `GetContextRemaining` and `NewContextWindow` (basic budget report and fresh
//! context-window request; full budgets land in W2-11; spec 0021f).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

pub struct GetContextRemainingTool {
    meta: ToolMeta,
}

impl GetContextRemainingTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "GetContextRemaining",
            "Check how much context window budget remains for this conversation. The report is an \
             estimate: context token counts combine measured usage from previous model responses \
             with an estimate for unmeasured messages. Call it before work with large intermediate \
             output or when a plan spans many steps.",
            json!({"type": "object", "properties": {}}),
        );
        meta.aliases = vec!["get_context_remaining".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.side_effect = SideEffect::None;
        Self { meta }
    }
}

pub struct NewContextWindowTool {
    meta: ToolMeta,
}

impl NewContextWindowTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "NewContextWindow",
            "Request a fresh context window for this conversation. Starting a new context window \
             summarizes the current conversation and continues in a new window with room to work. \
             The compaction runs when the current turn ends — it never interrupts running tools. \
             Anything you still need after the switch must be stated in `instruction` or be \
             re-readable from disk. Optional `instruction` tells the summary what to preserve.",
            json!({
                "type": "object",
                "properties": {
                    "instruction": {
                        "type": "string",
                        "description": "Optional guidance for what the summarized context must preserve (max 2000 characters)."
                    }
                }
            }),
        );
        meta.aliases = vec!["new_context_window".into()];
        meta.side_effect = SideEffect::Session;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(GetContextRemainingTool::new()));
    registry.register(std::sync::Arc::new(NewContextWindowTool::new()));
}

fn budget_fact(ctx: &ToolContext) -> Value {
    ctx.facts
        .get("context_budget")
        .cloned()
        .unwrap_or(Value::Null)
}

fn u64_field(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(|v| v.as_u64()).unwrap_or(0)
}

#[async_trait]
impl Tool for GetContextRemainingTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, _args: Value, ctx: &ToolContext) -> ToolResult {
        let budget = budget_fact(ctx);
        let window = u64_field(&budget, "window");
        let used = u64_field(&budget, "used");
        let measured = u64_field(&budget, "measured");
        let estimated = u64_field(&budget, "estimated");
        let system = u64_field(&budget, "system");
        let messages = u64_field(&budget, "messages");
        let tools = u64_field(&budget, "tools");
        let measured_input = u64_field(&budget, "measured_input");
        let measured_output = u64_field(&budget, "measured_output");
        let mut lines = vec![
            format!("context_tokens: {used} (measured {measured}, estimated {estimated})"),
            if window > 0 {
                format!("context_window: {window}")
            } else {
                "context_window: unknown".to_string()
            },
            if window > 0 {
                format!(
                    "remaining_tokens: {} (against the binding context limit)",
                    window.saturating_sub(used)
                )
            } else {
                "remaining_tokens: unknown (the model declares no context limit)".to_string()
            },
            "breakdown:".to_string(),
            format!("  system: {system}"),
            format!("  messages: {messages}"),
            format!("  tools: {tools}"),
            format!("  measured_input_tokens: {measured_input}"),
            format!("  measured_output_tokens: {measured_output}"),
        ];
        if lines.is_empty() {
            lines.push("context_tokens: 0".to_string());
        }
        let budget = ctx.facts.get("budget").cloned().unwrap_or(Value::Null);
        lines.extend(budget_report_lines(&budget));
        lines.push("note: estimates, not guarantees; re-check after large tool outputs.".into());
        let mut result = ToolResult::ok(lines.join("\n"));
        result.metadata = Some(json!({
            "window": window,
            "used": used,
            "remaining": if window > 0 { Some(window.saturating_sub(used)) } else { None },
            "budget": budget,
        }));
        result
    }
}

/// Render configured session/agent budget facts (`[budgets]`, spec 0023e).
fn budget_report_lines(budget: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    for scope in ["session", "agent"] {
        let Some(entry) = budget.get(scope) else {
            continue;
        };
        for (kind, label) in [
            ("tokens", "tokens"),
            ("turns", "turns"),
            ("wall_clock", "wall_clock_ms"),
        ] {
            let Some(value) = entry.get(kind) else {
                continue;
            };
            let used = value.get("used").and_then(Value::as_u64).unwrap_or(0);
            let limit = value.get("limit").and_then(Value::as_u64).unwrap_or(0);
            let remaining = value.get("remaining").and_then(Value::as_u64).unwrap_or(0);
            lines.push(format!(
                "{scope}_budget_{label}: used {used} / {limit} (remaining {remaining})"
            ));
        }
    }
    lines
}

#[async_trait]
impl Tool for NewContextWindowTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let instruction = match args.get("instruction") {
            None | Some(Value::Null) => None,
            Some(value) => {
                let Some(text) = value.as_str() else {
                    return ToolResult::err("instruction must be a string.");
                };
                if text.chars().count() > 2_000 {
                    return ToolResult::err("instruction must be at most 2000 characters.");
                }
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            }
        };
        let budget = budget_fact(ctx);
        let used = u64_field(&budget, "used");
        let mut result = ToolResult::ok(format!(
            "Fresh context window scheduled (context was ~{used} tokens). The compaction runs when \
             this turn ends; the next window starts from its summary. Anything you still need after \
             the switch must be stated in `instruction` or be re-readable from disk."
        ));
        result.note = Some(
            json!({
                "kind": "new_context_window_requested",
                "instruction": instruction,
            })
            .to_string(),
        );
        result.metadata = Some(json!({
            "scheduled": true,
            "used_tokens": used,
            "has_instruction": instruction.is_some(),
        }));
        result
    }
}
