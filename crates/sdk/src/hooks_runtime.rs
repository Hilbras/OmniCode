//! SDK lifecycle wiring for external hooks (spec 0024a): session start/end,
//! prompt submit, queued prompts, turn events, compaction, tasks, subagents
//! and durable `hook_decision` notes.

use std::path::{Path, PathBuf};

use omnicode_config::Config;
use omnicode_hooks::{
    HookContext, HookEvent, HookOutcome, HookRunner, decision_payload, prompt_block_reason,
    render_hook_result, rendered_context,
};
use serde_json::{Value, json};

use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Base hook context for a live session handle.
pub fn context_for(handle: &SessionHandle, cwd: &Path) -> HookContext {
    HookContext::new(handle.id(), handle.meta().title, cwd)
}

/// Build a runner for a session when `[[hooks]]` or enabled plugin hooks exist.
pub fn runner_for(handle: &SessionHandle, config: &Config, cwd: &Path) -> Option<HookRunner> {
    crate::plugins_runtime::runner_for(handle.home(), config, context_for(handle, cwd))
}

/// Append a durable `hook_decision` event when hooks matched.
pub fn record_outcome(
    handle: &SessionHandle,
    event: HookEvent,
    target: &str,
    outcome: &HookOutcome,
) {
    if outcome.matched == 0 {
        return;
    }
    let _ = handle.append_event("hook_decision", decision_payload(event, target, outcome));
}

/// Fire an event synchronously (outside async contexts) and record the
/// `hook_decision` note.
pub fn fire(
    handle: &SessionHandle,
    runner: Option<&HookRunner>,
    event: HookEvent,
    target: &str,
    extra: &Value,
) -> Option<HookOutcome> {
    let runner = runner?;
    let outcome = crate::runtime::block_on(runner.fire(event, target, extra));
    record_outcome(handle, event, target, &outcome);
    Some(outcome)
}

/// Outcome of the `UserPromptSubmit` hook before a turn runs.
pub enum PromptHook {
    /// Proceed with the model call; events are hook reminders to fold in.
    Continue(Vec<SdkEvent>),
    /// Skip the model call this turn; events include the block reminder.
    Blocked(Vec<SdkEvent>),
}

/// Run `UserPromptSubmit` after `prompt_submitted` was recorded: blocked
/// prompts skip the model call; allowed context is injected as reminders.
pub fn user_prompt_submit(
    handle: &SessionHandle,
    runner: Option<&HookRunner>,
    text: &str,
) -> PromptHook {
    let Some(runner) = runner else {
        return PromptHook::Continue(Vec::new());
    };
    let extra = json!({ "prompt": text, "is_steer": false });
    let outcome = crate::runtime::block_on(runner.fire(HookEvent::UserPromptSubmit, text, &extra));
    if outcome.matched == 0 {
        return PromptHook::Continue(Vec::new());
    }
    let mut events = Vec::new();
    if let Ok(ev) = handle.append_event(
        "hook_decision",
        decision_payload(HookEvent::UserPromptSubmit, text, &outcome),
    ) {
        events.push(ev);
    }
    if let Some(reason) = prompt_block_reason(&outcome.results) {
        let block = render_hook_result(HookEvent::UserPromptSubmit, &reason);
        if let Ok(ev) = handle.append_event(
            "reminder_injected",
            json!({ "source": "hook_result", "text": block }),
        ) {
            events.push(ev);
        }
        return PromptHook::Blocked(events);
    }
    for rendered in rendered_context(HookEvent::UserPromptSubmit, &outcome.results) {
        if let Ok(ev) = handle.append_event(
            "reminder_injected",
            json!({ "source": "user_prompt_submit_hook", "text": rendered }),
        ) {
            events.push(ev);
        }
    }
    PromptHook::Continue(events)
}

/// Fire `UserPromptQueued` when input is queued while a turn runs.
#[allow(clippy::too_many_arguments)]
pub fn user_prompt_queued(
    home: &Path,
    config: &Config,
    cwd: &Path,
    session_id: &str,
    session_title: &str,
    prompt_id: &str,
    prompt: &str,
    queue_length: usize,
) {
    let ctx = HookContext::new(session_id, session_title, cwd);
    let Some(runner) = crate::plugins_runtime::runner_for(home, config, ctx) else {
        return;
    };
    let extra = json!({
        "prompt_id": prompt_id,
        "prompt": prompt,
        "queue_length": queue_length,
    });
    let _ = crate::runtime::block_on(runner.fire(HookEvent::UserPromptQueued, prompt, &extra));
}

/// Fire `SessionStart` for a session (source `startup` or `resume`).
#[allow(clippy::too_many_arguments)]
pub fn session_start_for(
    handle: Option<&SessionHandle>,
    config: &Config,
    cwd: &Path,
    session_id: &str,
    session_title: &str,
    source: &str,
) {
    let ctx = HookContext::new(session_id, session_title, cwd);
    let home = handle
        .map(|h| h.home().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let Some(runner) = crate::plugins_runtime::runner_for(&home, config, ctx) else {
        return;
    };
    let model = config.model.model.clone();
    let profile = handle
        .and_then(|h| h.main_agent_profile())
        .map(|p| p.name)
        .unwrap_or_default();
    let extra = json!({
        "source": source,
        "model": model,
        "profile": profile,
    });
    let outcome = crate::runtime::block_on(runner.fire(HookEvent::SessionStart, source, &extra));
    if let Some(handle) = handle {
        record_outcome(handle, HookEvent::SessionStart, source, &outcome);
    }
}

/// Fire `SessionEnd` (reason `exit` or `archive`).
pub fn session_end(handle: &SessionHandle, config: &Config, cwd: &Path, reason: &str) {
    let Some(runner) = runner_for(handle, config, cwd) else {
        return;
    };
    let extra = json!({ "reason": reason });
    fire(handle, Some(&runner), HookEvent::SessionEnd, reason, &extra);
}

/// Fire `SessionHeartbeat` with the current uptime.
pub fn session_heartbeat(
    home: &Path,
    config: &Config,
    cwd: &Path,
    session_id: &str,
    session_title: &str,
    uptime_ms: u64,
) {
    let ctx = HookContext::new(session_id, session_title, cwd);
    let Some(runner) = crate::plugins_runtime::runner_for(home, config, ctx) else {
        return;
    };
    if !runner.has_hooks_for(HookEvent::SessionHeartbeat) {
        return;
    }
    let extra = json!({ "uptime_ms": uptime_ms });
    let _ = crate::runtime::block_on(runner.fire(HookEvent::SessionHeartbeat, "", &extra));
}

/// Fire `TurnStarted` / `StopFailure` / `Interrupt` for one turn, appending
/// the durable `hook_decision` note when hooks matched.
pub fn turn_event(
    handle: &SessionHandle,
    runner: Option<&HookRunner>,
    event: HookEvent,
    target: &str,
    extra: &Value,
) -> Option<SdkEvent> {
    let runner = runner?;
    let outcome = crate::runtime::block_on(runner.fire(event, target, extra));
    if outcome.matched == 0 {
        return None;
    }
    handle
        .append_event("hook_decision", decision_payload(event, target, &outcome))
        .ok()
}

/// Fire `PreCompact` / `PostCompact` around a compaction run.
pub fn compact_event(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    event: HookEvent,
    trigger: &str,
    extra: &Value,
) {
    let Some(runner) = runner_for(handle, config, cwd) else {
        return;
    };
    fire(handle, Some(&runner), event, trigger, extra);
}

/// Fire `TaskStarted` / `Notification` from the task manager event sink.
pub fn task_event(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    event: HookEvent,
    target: &str,
    extra: &Value,
) {
    let Some(runner) = runner_for(handle, config, cwd) else {
        return;
    };
    let _ = fire(handle, Some(&runner), event, target, extra);
}
