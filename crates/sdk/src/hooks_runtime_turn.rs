//! SDK hook turn lifecycle helpers (spec 0024a): blocked prompt turns,
//! `TurnStarted`/`StopFailure`/`Interrupt`, compaction, tasks and record-only
//! prompt hooks.

use std::path::Path;

use omnicode_config::Config;
use omnicode_hooks::{HookContext, HookEvent, HookRunner};
use serde_json::{Value, json};

use crate::errors::SdkResult;
use crate::events::SdkEvent;
use crate::hooks_runtime::{
    PromptHook, compact_event, runner_for, task_event, turn_event, user_prompt_submit,
};
use crate::session::SessionHandle;

/// Build a runner and run `UserPromptSubmit` before a turn. Returns the
/// runner, durable hook events and whether the prompt was blocked.
pub fn prepare_turn(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    text: &str,
) -> (Option<HookRunner>, Vec<SdkEvent>, bool) {
    let runner = runner_for(handle, config, cwd);
    let hook = user_prompt_submit(handle, runner.as_ref(), text);
    match hook {
        PromptHook::Blocked(events) => (runner, events, true),
        PromptHook::Continue(events) => (runner, events, false),
    }
}

/// Build the turn result for a prompt blocked by `UserPromptSubmit`.
pub fn blocked_turn(
    handle: &SessionHandle,
    delivered_before: Vec<SdkEvent>,
    prompt_event: SdkEvent,
    hook_events: Vec<SdkEvent>,
) -> SdkResult<crate::session::Turn> {
    let mut events = delivered_before;
    events.push(prompt_event);
    events.extend(hook_events);
    events.sort_by_key(|e| e.seq);
    let last_seq = events.last().map(|e| e.seq).unwrap_or(0);
    let state = handle.events()?;
    let turn = state
        .iter()
        .filter(|e| e.kind == "prompt_submitted")
        .count() as u64;
    Ok(crate::session::Turn {
        session_id: handle.id(),
        turn,
        seq: last_seq,
        events,
    })
}

fn turn_id(handle: &SessionHandle) -> u64 {
    handle
        .events()
        .map(|events| {
            events
                .iter()
                .filter(|event| event.kind == "prompt_submitted")
                .count() as u64
        })
        .unwrap_or(0)
}

/// Fire `TurnStarted` with the origin facts for this turn.
pub fn turn_started(
    handle: &SessionHandle,
    runner: Option<&HookRunner>,
    hidden: bool,
    prompt: &str,
) -> Option<SdkEvent> {
    let origin_kind = if hidden { "system_trigger" } else { "user" };
    let origin_name = if hidden { json!("goal") } else { Value::Null };
    let extra = json!({
        "turn_id": turn_id(handle),
        "origin_kind": origin_kind,
        "origin_name": origin_name,
        "prompt": prompt,
    });
    turn_event(handle, runner, HookEvent::TurnStarted, origin_kind, &extra)
}

/// Fire `StopFailure` (failed turn) or `Interrupt` (cancelled turn) and return
/// the durable `hook_decision` events.
pub fn turn_end(
    handle: &SessionHandle,
    runner: Option<&HookRunner>,
    outcome: omnicode_agent::TurnOutcome,
    events: &[omnicode_agent::AgentEvent],
) -> Vec<SdkEvent> {
    use omnicode_agent::TurnOutcome;
    let mut out = Vec::new();
    let turn = turn_id(handle);
    match outcome {
        TurnOutcome::Failed => {
            let message = events
                .iter()
                .rev()
                .filter(|event| event.kind == "note")
                .find_map(|event| {
                    event
                        .payload
                        .get("error")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| "turn failed".into());
            let kind = events
                .iter()
                .rev()
                .filter(|event| event.kind == "note")
                .find_map(|event| {
                    event
                        .payload
                        .get("error_class")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| "TurnError".into());
            let extra = json!({ "error_type": kind, "error_message": message });
            if let Some(event) = turn_event(handle, runner, HookEvent::StopFailure, &kind, &extra) {
                out.push(event);
            }
        }
        TurnOutcome::Cancelled => {
            let extra = json!({ "turn_id": turn, "reason": "cancelled" });
            if let Some(event) = turn_event(handle, runner, HookEvent::Interrupt, "", &extra) {
                out.push(event);
            }
        }
        _ => {}
    }
    out
}

/// Fire `PreCompact` before compaction begins.
pub fn pre_compact(handle: &SessionHandle, config: &Config, trigger: &str, token_count: u64) {
    let extra = json!({ "trigger": trigger, "token_count": token_count });
    compact_event(
        handle,
        config,
        &handle.options.cwd,
        HookEvent::PreCompact,
        trigger,
        &extra,
    );
}

/// Fire `PostCompact` after compaction is applied.
pub fn post_compact(
    handle: &SessionHandle,
    config: &Config,
    trigger: &str,
    estimated_token_count: u64,
) {
    let extra = json!({
        "trigger": trigger,
        "estimated_token_count": estimated_token_count,
    });
    compact_event(
        handle,
        config,
        &handle.options.cwd,
        HookEvent::PostCompact,
        trigger,
        &extra,
    );
}

/// Translate a task-manager event into `TaskStarted` / `Notification` hooks.
pub fn task_event_from_payload(
    handle: &SessionHandle,
    config: &Config,
    kind: &str,
    payload: &Value,
) {
    let cwd = handle.options.cwd.clone();
    match kind {
        "task_created" => {
            let task_kind = payload
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("process");
            let extra = json!({
                "task_id": payload.get("task_id"),
                "kind": task_kind,
                "description": payload.get("description"),
                "status": payload.get("status"),
                "detached": payload.get("detached"),
                "started_at": payload.get("started_at"),
            });
            task_event(
                handle,
                config,
                &cwd,
                HookEvent::TaskStarted,
                task_kind,
                &extra,
            );
        }
        "task_completed" => {
            let status = payload
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("completed");
            let task_kind = payload
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("process");
            let notification_type = format!("task.{status}");
            let description = payload
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let error = payload.get("error").and_then(|v| v.as_str());
            let body = match error {
                Some(error) if !error.is_empty() => {
                    format!("{description} {status}. Reason: {error}")
                }
                _ => format!("{description} {status}."),
            };
            let extra = json!({
                "notification_type": notification_type,
                "title": format!("Background {task_kind} {status}"),
                "severity": if status == "completed" { "info" } else { "warning" },
                "body": body,
                "source_kind": "background_task",
                "source_id": payload.get("task_id"),
                "task_id": payload.get("task_id"),
                "status": status,
            });
            task_event(
                handle,
                config,
                &cwd,
                HookEvent::Notification,
                &notification_type,
                &extra,
            );
        }
        _ => {}
    }
}

/// Record-only prompt path: run `UserPromptSubmit`/`TurnStarted` hooks and
/// return the prompt event plus any hook events.
pub fn record_only_prompt(
    handle: &SessionHandle,
    config: &Config,
    text: &str,
) -> SdkResult<crate::session::Turn> {
    let cwd = handle.options.cwd.clone();
    crate::cron_runtime::tick_all(handle, config, &cwd);
    let event = handle.append_event("prompt_submitted", json!({ "text": text }))?;
    let runner = runner_for(handle, config, &cwd);
    let mut events = vec![event.clone()];
    let (mut hook_events, _) = match user_prompt_submit(handle, runner.as_ref(), text) {
        PromptHook::Blocked(events) => (events, true),
        PromptHook::Continue(events) => (events, false),
    };
    events.append(&mut hook_events);
    if let Some(started) = turn_started(handle, runner.as_ref(), false, text) {
        events.push(started);
    }
    events.sort_by_key(|e| e.seq);
    let last_seq = events.last().map(|e| e.seq).unwrap_or(0);
    let state = handle
        .events()
        .map(|all| all.iter().filter(|e| e.kind == "prompt_submitted").count() as u64)
        .unwrap_or(1);
    Ok(crate::session::Turn {
        session_id: handle.id(),
        turn: state,
        seq: last_seq,
        events,
    })
}

/// Fire `SessionEnd` from a host surface without a live handle (TUI exit).
pub fn session_end_for(
    home: &Path,
    config: &Config,
    cwd: &Path,
    session_id: &str,
    session_title: &str,
    reason: &str,
) {
    let ctx = HookContext::new(session_id, session_title, cwd);
    let Some(runner) = crate::plugins_runtime::runner_for(home, config, ctx) else {
        return;
    };
    let extra = json!({ "reason": reason });
    let _ = crate::runtime::block_on(runner.fire(HookEvent::SessionEnd, reason, &extra));
}

/// Fire `SubagentStart` / `SubagentStop` hooks from parent lifecycle events.
pub fn subagent_event_from_record(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    record: &omnicode_protocol::EventRecord,
) {
    use omnicode_hooks::HookEvent;
    let Some(runner) = crate::hooks_runtime::runner_for(handle, config, cwd) else {
        return;
    };
    match record.kind.as_str() {
        "agent_spawned" => {
            let name = record
                .payload
                .get("subagent_type")
                .and_then(|v| v.as_str())
                .unwrap_or("agent");
            let agent_id = record
                .payload
                .get("agent_id")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let prompt = handle
                .with_store(|store| {
                    let records = store
                        .records(&handle.id(), agent_id)
                        .map_err(|_| crate::errors::SdkError::internal("records unavailable"))?;
                    Ok(records
                        .iter()
                        .find(|r| r.kind == "prompt_submitted")
                        .and_then(|r| r.payload.get("text").and_then(|v| v.as_str()))
                        .unwrap_or("")
                        .to_string())
                })
                .unwrap_or_default();
            let extra = json!({
                "agent_name": name,
                "prompt": prompt,
            });
            let _ = crate::hooks_runtime::fire(
                handle,
                Some(&runner),
                HookEvent::SubagentStart,
                name,
                &extra,
            );
        }
        "agent_completed" | "agent_failed" => {
            let name = record
                .payload
                .get("subagent_type")
                .and_then(|v| v.as_str())
                .unwrap_or("agent");
            let response = record
                .payload
                .get("result_preview")
                .or_else(|| record.payload.get("error"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let extra = json!({ "agent_name": name, "response": response });
            let _ = crate::hooks_runtime::fire(
                handle,
                Some(&runner),
                HookEvent::SubagentStop,
                name,
                &extra,
            );
        }
        _ => {}
    }
}
