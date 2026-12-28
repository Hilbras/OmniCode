//! Async hook trigger helpers bound to a shared rule set and session context.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::HookOutcome;
use crate::HookSet;
use crate::limits::TOOL_OUTPUT_EXCERPT_CHARS;
use crate::types::{HookContext, HookEvent, HookResult};

/// Runtime handle passed into the agent loop and SDK lifecycle: holds the
/// validated rules plus base session facts.
#[derive(Clone)]
pub struct HookRunner {
    set: Arc<HookSet>,
    ctx: HookContext,
}

impl std::fmt::Debug for HookRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HookRunner")
            .field("hooks", &self.set.defs().len())
            .field("session_id", &self.ctx.session_id)
            .finish_non_exhaustive()
    }
}

impl HookRunner {
    pub fn new(set: Arc<HookSet>, ctx: HookContext) -> Self {
        Self { set, ctx }
    }

    pub fn set(&self) -> &HookSet {
        &self.set
    }

    pub fn context(&self) -> &HookContext {
        &self.ctx
    }

    pub fn update_title(&mut self, title: impl Into<String>) {
        self.ctx.session_title = title.into();
    }

    pub fn cwd(&self) -> PathBuf {
        self.ctx.cwd.clone()
    }

    pub fn has_hooks_for(&self, event: HookEvent) -> bool {
        self.set.has_hooks_for(event)
    }

    /// Fire one event for all matching hooks; block wins over approve.
    pub async fn fire(&self, event: HookEvent, matcher_value: &str, extra: &Value) -> HookOutcome {
        self.set
            .trigger(event, &self.ctx, matcher_value, extra)
            .await
    }
}

/// Durable `hook_decision` event payload for a matched event outcome.
pub fn decision_payload(event: HookEvent, matcher_value: &str, outcome: &HookOutcome) -> Value {
    json!({
        "event": event.as_str(),
        "target": matcher_value,
        "action": outcome.decision_kind(),
        "reason": outcome.decision_reason(),
        "matched": outcome.matched,
        "failed": outcome.results.iter().filter(|r| result_failed(r)).count(),
    })
}

/// Build the `PostToolUse` / `PostToolUseFailure` extra payload.
pub fn post_tool_payload(
    tool_name: &str,
    tool_input: &Value,
    tool_call_id: &str,
    output: &str,
    is_error: bool,
) -> Value {
    if is_error {
        json!({
            "tool_name": tool_name,
            "tool_input": tool_input,
            "tool_call_id": tool_call_id,
            "error": error_payload(output),
        })
    } else {
        json!({
            "tool_name": tool_name,
            "tool_input": tool_input,
            "tool_call_id": tool_call_id,
            "tool_output": excerpt(output),
        })
    }
}

pub fn excerpt(output: &str) -> String {
    output
        .chars()
        .take(TOOL_OUTPUT_EXCERPT_CHARS)
        .collect::<String>()
}

/// Normalized error object for hook payloads (`type`, `message`).
pub fn error_payload(message: &str) -> Value {
    let trimmed = message.trim();
    let (kind, detail) = trimmed
        .split_once(':')
        .filter(|(kind, _)| !kind.trim().is_empty() && !kind.contains(' '))
        .map(|(kind, detail)| (kind.trim().to_string(), detail.trim().to_string()))
        .unwrap_or_else(|| ("ToolError".to_string(), trimmed.to_string()));
    json!({ "type": kind, "message": detail })
}

/// Whether a result should be logged as failed (non-zero exit except 2,
/// timeout or spawn error).
pub fn result_failed(result: &HookResult) -> bool {
    result.timed_out
        || result.errored
        || result.exit_code.is_some_and(|code| code != 0 && code != 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_and_post_tool_payloads() {
        let err = error_payload("BashError: command not found");
        assert_eq!(err["type"], "BashError");
        assert_eq!(err["message"], "command not found");
        let plain = error_payload("boom");
        assert_eq!(plain["type"], "ToolError");
        assert_eq!(plain["message"], "boom");
        let post = post_tool_payload("Write", &json!({"path": "a"}), "c1", "ok", false);
        assert_eq!(post["tool_name"], "Write");
        assert_eq!(post["tool_output"], "ok");
        assert!(post.get("error").is_none());
        let fail = post_tool_payload("Bash", &json!({"command": "x"}), "c2", "not found", true);
        assert_eq!(fail["error"]["type"], "ToolError");
        assert!(fail.get("tool_output").is_none());
    }
}
