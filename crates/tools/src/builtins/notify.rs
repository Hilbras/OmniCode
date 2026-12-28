//! `NotifyUser` — progress updates to the end user (spec 0021e).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

pub const NOTIFY_USER_DELIVERED_OUTPUT: &str = "Update shown to the user.";
pub const NOTIFY_USER_EMPTY_MESSAGE: &str = "message must not be empty.";
pub const NOTIFY_USER_SUPPRESSED_OUTPUT: &str =
    "Notifications are disabled; the update was not displayed.";

pub const DESCRIPTION: &str = "Show the end user a progress update without ending your turn. Main-agent and subagent \
updates appear together in the TUI's Updates panel, with source labels added automatically. The panel keeps every \
update in order until the main agent starts a new turn.\n\n\
When to use: early in a multi-step task describe your approach; report meaningful findings and phase conclusions; \
before a long-running step say what you are waiting for and why; when blocked explain the blocker and your next step.\n\n\
How to use: write in the end user's language in light Markdown, opening with a short paragraph (conclusion and \
evidence), then a few bullets or short paragraphs with file paths and excerpts. Keep the whole update under roughly \
1000 characters. Do not ask questions, request decisions, or deliver the final answer. Do not add an agent name or \
prefix. Batch the update with your next tool calls when possible.";

pub struct NotifyUserTool {
    meta: ToolMeta,
}

impl NotifyUserTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "NotifyUser",
            DESCRIPTION,
            json!({
                "type": "object",
                "properties": {
                    "message": {
                        "type": "string",
                        "description": "The update to show the user: a short intro paragraph followed by a few bullet points of light Markdown, in the user's language, under ~1000 characters."
                    }
                },
                "required": ["message"]
            }),
        );
        meta.aliases = vec!["notify_user".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.side_effect = SideEffect::None;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(NotifyUserTool::new()));
}

fn enabled(ctx: &ToolContext) -> bool {
    if let Some(flag) = ctx.facts.get("notify_user").and_then(|v| v.as_bool()) {
        return flag;
    }
    std::env::var("OMNICODE_NOTIFY_USER").ok().is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        )
    })
}

#[async_trait]
impl Tool for NotifyUserTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(message) = args.get("message").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'message'");
        };
        if message.trim().is_empty() {
            return ToolResult::err(NOTIFY_USER_EMPTY_MESSAGE);
        }
        if !enabled(ctx) {
            return ToolResult::ok(NOTIFY_USER_SUPPRESSED_OUTPUT);
        }
        if let Some(port) = &ctx.notify_port
            && let Err(e) = port.notify(message)
        {
            return ToolResult::err(format!("notify failed: {e}"));
        }
        let mut result = ToolResult::ok(NOTIFY_USER_DELIVERED_OUTPUT);
        result.note = Some(json!({"kind": "notify_user", "message": message}).to_string());
        result.metadata = Some(json!({"notified": true, "chars": message.chars().count()}));
        result
    }
}
