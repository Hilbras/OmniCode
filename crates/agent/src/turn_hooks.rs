//! External hook dispatch inside the agent loop: PreToolUse / PostToolUse /
//! PermissionRequest / PermissionResult on the batch, Stop continuation in
//! the turn loop. Hook failures fail open and never block the turn.

use omnicode_hooks::{
    HookDecision, HookEvent, HookOutcome, STOP_CONTINUATION_CAP, decision_payload,
    post_tool_payload,
};
use omnicode_providers::{Message, ToolCallOut};
use omnicode_tools::ToolMeta;
use serde_json::{Value, json};

use crate::turn_batch::Batch;
use crate::{AgentConfig, AgentEvent, TurnHooks};

impl<H: TurnHooks> Batch<'_, H> {
    // Hook dispatch helpers shared by admission, approval and result paths.

    /// Fire one hook event and emit a `hook_decision` event when hooks ran.
    pub(crate) async fn hook_fire(
        &mut self,
        event: HookEvent,
        target: &str,
        extra: &Value,
    ) -> Option<HookOutcome> {
        let runner = self.config.hooks.as_ref()?.clone();
        let outcome = runner.fire(event, target, extra).await;
        if outcome.matched > 0 {
            self.push(AgentEvent {
                kind: "hook_decision".into(),
                payload: decision_payload(event, target, &outcome),
            });
        }
        Some(outcome)
    }

    /// Run `PreToolUse` before permission adjudication (static denies are
    /// already evaluated by the caller, so approve can never override them).
    pub(crate) async fn pre_tool_use(
        &mut self,
        call: &ToolCallOut,
        meta: &ToolMeta,
    ) -> Option<HookDecision> {
        let extra = json!({
            "tool_name": meta.name,
            "tool_input": call.args,
            "tool_call_id": call.id,
        });
        let outcome = self
            .hook_fire(HookEvent::PreToolUse, &meta.name, &extra)
            .await?;
        outcome.decision
    }

    /// Fire `PermissionRequest` just before waiting for the user.
    pub(crate) async fn permission_request(&mut self, call: &ToolCallOut, action: &str) {
        let extra = json!({
            "tool_call_id": call.id,
            "tool_name": call.name,
            "action": action,
            "tool_input": call.args,
        });
        self.hook_fire(HookEvent::PermissionRequest, &call.name, &extra)
            .await;
    }

    /// Fire `PermissionResult` after the user (or fail-closed default) decided.
    pub(crate) async fn permission_result(
        &mut self,
        call: &ToolCallOut,
        action: &str,
        decision: &str,
        scope: Option<&str>,
    ) {
        let extra = json!({
            "tool_call_id": call.id,
            "tool_name": call.name,
            "action": action,
            "tool_input": call.args,
            "decision": decision,
            "scope": scope,
        });
        self.hook_fire(HookEvent::PermissionResult, &call.name, &extra)
            .await;
    }

    /// Fire `PostToolUse` on success and `PostToolUseFailure` on error.
    pub(crate) async fn post_tool_use(&mut self, call: &ToolCallOut, output: &str, is_error: bool) {
        let event = if is_error {
            HookEvent::PostToolUseFailure
        } else {
            HookEvent::PostToolUse
        };
        let extra = post_tool_payload(&call.name, &call.args, &call.id, output, is_error);
        self.hook_fire(event, &call.name, &extra).await;
    }

    /// Refuse a call and fire `PostToolUseFailure` (blocked call).
    pub(crate) async fn refuse_with_hook(&mut self, call: &ToolCallOut, content: &str) {
        self.refuse(call, content);
        let extra = post_tool_payload(&call.name, &call.args, &call.id, content, true);
        self.hook_fire(HookEvent::PostToolUseFailure, &call.name, &extra)
            .await;
    }
}

/// Stateful Stop-hook continuation counter for one turn (cap 8 per turn).
#[derive(Default)]
pub(crate) struct StopState {
    continuations: u32,
}

/// Run the `Stop` hook when the model is about to end the turn. When a hook
/// blocks, append the continuation message and return `true` to keep looping.
pub(crate) async fn maybe_stop_continue<H: TurnHooks>(
    config: &AgentConfig,
    history: &mut Vec<Message>,
    events: &mut Vec<AgentEvent>,
    hooks: &H,
    state: &mut StopState,
) -> bool {
    let Some(runner) = &config.hooks else {
        return false;
    };
    if state.continuations >= STOP_CONTINUATION_CAP {
        return false;
    }
    let extra = json!({ "stop_hook_active": state.continuations > 0 });
    let outcome = runner.fire(HookEvent::Stop, "", &extra).await;
    if outcome.matched == 0 {
        return false;
    }
    let decision_event = AgentEvent {
        kind: "hook_decision".into(),
        payload: decision_payload(HookEvent::Stop, "", &outcome),
    };
    hooks.on_event(&decision_event);
    events.push(decision_event);
    let Some(reason) = outcome.block_reason() else {
        return false;
    };
    state.continuations += 1;
    history.push(Message::injected(reason.clone()));
    let reminder = AgentEvent {
        kind: "reminder_injected".into(),
        payload: json!({ "source": "stop_hook", "text": reason }),
    };
    hooks.on_event(&reminder);
    events.push(reminder);
    true
}
