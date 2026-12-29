//! Runtime budget and fresh-window glue kept out of `runtime_turn.rs` (spec 0023e).

use std::path::Path;

use omnicode_config::Config;
use serde_json::json;

use crate::errors::SdkResult;
use crate::events::{EventFilter, SdkEvent};
use crate::execution::ClaimGuard;
use crate::session::{SessionHandle, Turn};

/// Append a durable `budget_reached` event when prior session/agent totals
/// already meet a configured limit.
fn pre_turn_breach(
    handle: &SessionHandle,
    config: &Config,
    prompt_seq: u64,
    now_ms: i64,
) -> SdkResult<Option<SdkEvent>> {
    let events = handle.events()?;
    let before: Vec<SdkEvent> = events
        .into_iter()
        .filter(|event| event.seq < prompt_seq)
        .collect();
    let budgets = config.budgets.resolve();
    let started = before.first().map(|event| event.ts).unwrap_or(now_ms);
    let session_usage = crate::usage::usage_totals(&before);
    let agent_usage = crate::usage::usage_for_agent(&before, omnicode_session::MAIN_AGENT);
    let breach = crate::usage::check_budget(
        crate::usage::SCOPE_SESSION,
        &budgets.session,
        &session_usage,
        started,
        now_ms,
    )
    .or_else(|| {
        crate::usage::check_budget(
            crate::usage::SCOPE_AGENT,
            &budgets.agent,
            &agent_usage,
            started,
            now_ms,
        )
    });
    match breach {
        Some(breach) => Ok(Some(
            handle.append_event("budget_reached", breach.payload())?,
        )),
        None => Ok(None),
    }
}

/// If a session/agent limit is already met before the model call, append the
/// durable `budget_reached` event, release the claim and return the stopped turn.
pub(crate) fn check_turn_budget(
    handle: &SessionHandle,
    config: &Config,
    prompt_event: &SdkEvent,
    now_ms: i64,
    claim: &mut Option<ClaimGuard>,
) -> SdkResult<Option<Turn>> {
    let Some(event) = pre_turn_breach(handle, config, prompt_event.seq, now_ms)? else {
        return Ok(None);
    };
    if let Some(guard) = claim.take() {
        let _ = guard.release(omnicode_session::claims::OUTCOME_FAILURE);
    }
    let turn = handle
        .events()?
        .iter()
        .filter(|item| item.kind == "prompt_submitted")
        .count() as u64;
    Ok(Some(Turn {
        session_id: handle.id(),
        turn,
        seq: event.seq,
        events: vec![prompt_event.clone(), event],
    }))
}

/// Attach context facts (including configured budget state) and the per-turn
/// budget bound to the agent config.
#[allow(clippy::too_many_arguments)]
pub(crate) fn attach_context_budget(
    agent_config: &mut omnicode_agent::AgentConfig,
    config: &Config,
    current_events: &[SdkEvent],
    before_turn: &[SdkEvent],
    history: &[omnicode_providers::Message],
    tools: Vec<omnicode_providers::ToolSpec>,
    window: u64,
    now_ms: i64,
) {
    let budgets = config.budgets.resolve();
    let mut context_facts = crate::runtime_helpers::context_budget_facts(
        current_events,
        history,
        agent_config.system.as_deref(),
        tools,
        window,
    );
    if let Some(budget) = crate::usage::budget_facts(&budgets, current_events, now_ms)
        && let Some(map) = context_facts.as_object_mut()
    {
        map.insert("budget".into(), budget);
    }
    agent_config.context_facts = context_facts;
    agent_config.budget = crate::usage::turn_budget(&budgets, before_turn, now_ms);
}

/// Run the end-of-turn `NewContextWindow` compaction when the turn requested it.
pub(crate) fn handle_new_context_window(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    result_events: &[omnicode_agent::AgentEvent],
    recorded: &mut Vec<SdkEvent>,
) {
    let Some(instruction) = crate::context::requested_instruction(result_events) else {
        return;
    };
    let before_seq = handle.last_seq().unwrap_or(0);
    match crate::context::apply_new_context_window(handle, config, cwd, instruction.as_deref()) {
        Ok(Some(_)) => {
            if let Ok(added) = handle.events_after(before_seq, &EventFilter::all()) {
                recorded.extend(added);
            }
        }
        Ok(None) => {}
        Err(err) => {
            if let Ok(note) = handle.append_event(
                "note",
                json!({ "kind": "new_context_window_failed", "error": err.message }),
            ) {
                recorded.push(note);
            }
        }
    }
}
