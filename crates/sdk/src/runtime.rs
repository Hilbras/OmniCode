//! Runtime: wires config + credentials + provider adapters + agent loop into
//! one prompt turn, recording every durable fact on the session wire log.

use std::path::Path;

use omnicode_agent::CancelToken;
use omnicode_config::Config;
use serde_json::json;

use crate::approvals::{ApprovalHandler, QuestionHandler};
use crate::errors::SdkResult;
use crate::execution::ClaimGuard;
use crate::session::SessionHandle;

pub use crate::runtime_config::{
    ResolvedAuxRuntime, ResolvedRuntime, auxiliary_overrides, resolve_aux_runtime, resolve_runtime,
    runtime_alias, runtime_configured, split_model_alias,
};
pub use crate::runtime_helpers::block_on;
pub use crate::runtime_history::history_from_events;

/// Host callbacks for one prompt turn: tool approvals + interactive questions.
pub struct PromptInteractions {
    pub approval: ApprovalHandler,
    pub question: Option<QuestionHandler>,
}

/// Per-turn control inputs passed to the turn executor.
pub(crate) struct TurnControl<'a> {
    pub model_override: Option<&'a str>,
    pub interactions: PromptInteractions,
    pub plan_mode: bool,
    pub cancel: CancelToken,
}

/// Run a prompt turn: commit the write-ahead claim, record `prompt_submitted`
/// and execute the agent loop. On model/config errors the prompt is recorded
/// and a `note` error is appended; the claim is released as failure.
#[allow(clippy::too_many_arguments)]
pub fn run_prompt(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    text: &str,
    model_override: Option<&str>,
    interactions: PromptInteractions,
    plan_mode: bool,
    cancel: CancelToken,
) -> SdkResult<crate::session::Turn> {
    let claim = ClaimGuard::begin(handle)?;
    // Drain-start orphan reconciliation: a crash after the durable tool_call
    // (before its tool_result) leaves stale calls; mark them failed first.
    crate::orphan::reconcile_orphans(handle)?;
    crate::cron_runtime::tick_all(handle, config, cwd);
    let task_manager = crate::task_runtime::session_task_manager(handle, config);
    let delivered_before = crate::task_runtime::deliver_if_enabled(handle, &task_manager);
    let hidden_prompt = handle.take_hidden_next_prompt();
    let mut prompt_payload = json!({ "text": text });
    if hidden_prompt {
        prompt_payload["hidden"] = json!(true);
    }
    let prompt_event = handle.append_event("prompt_submitted", prompt_payload)?;
    let input = crate::runtime_turn::TurnInput {
        delivered_before,
        prompt_event,
        hidden_prompt,
    };
    let control = TurnControl {
        model_override,
        interactions,
        plan_mode,
        cancel,
    };
    crate::runtime_turn::execute_prompt_turn(handle, config, cwd, text, control, input, claim)
}

/// Whether the turn executed a successful plan-mode enter/exit tool call.
pub(crate) fn plan_tool_flags(events: &[omnicode_agent::AgentEvent]) -> (bool, bool) {
    let flag = |name: &str| {
        events.iter().any(|e| {
            e.kind == "tool_result"
                && e.payload.get("name").and_then(|v| v.as_str()) == Some(name)
                && e.payload.get("is_error").and_then(|v| v.as_bool()) == Some(false)
        })
    };
    (flag("ExitPlanMode"), flag("EnterPlanMode"))
}
