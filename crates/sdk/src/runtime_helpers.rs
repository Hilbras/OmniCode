//! Runtime helpers kept out of `runtime.rs` for size.

use std::path::Path;

use serde_json::{Value, json};

use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::session::SessionHandle;
use omnicode_egress::CredentialStore;

/// Record a session-only credential for a provider (helper for hosts).
pub fn store_api_key(home: &Path, provider_id: &str, key: &str) -> SdkResult<()> {
    CredentialStore::new(home)
        .set(provider_id, key)
        .map_err(|e| SdkError::config(e.to_string()))
}

/// Parse a JSON payload into a typed value (helper for hosts).
pub fn payload_text(payload: &Value) -> String {
    payload
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// Build the `context_budget` facts object for the context tools (basic
/// estimate: system + messages + tools; measured usage from durable turn notes).
pub fn context_budget_facts(
    events: &[crate::events::SdkEvent],
    history: &[omnicode_providers::Message],
    system: Option<&str>,
    tools: Vec<omnicode_providers::ToolSpec>,
    window: u64,
) -> Value {
    let system_tokens = crate::compaction_core::estimate_tokens(system.unwrap_or(""));
    let messages_tokens = crate::compaction_core::estimate_tokens_for_messages(history);
    let tools_tokens = crate::compaction_core::estimate_tokens_for_tools(&tools);
    let estimated = system_tokens + messages_tokens + tools_tokens;
    let mut measured_input = 0u64;
    let mut measured_output = 0u64;
    for event in events {
        if event.kind == "note"
            && let Some(usage) = event.payload.get("usage")
        {
            measured_input += usage
                .get("input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            measured_output += usage
                .get("output_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
        }
    }
    let measured = measured_input + measured_output;
    let used = measured.max(estimated);
    serde_json::json!({
        "window": window,
        "used": used,
        "measured": measured,
        "estimated": estimated,
        "system": system_tokens,
        "messages": messages_tokens,
        "tools": tools_tokens,
        "measured_input": measured_input,
        "measured_output": measured_output,
    })
}

/// Build the tool registry for a session: builtins + skills tool if skills
/// exist, plus the system-prompt skill listing.
pub(crate) fn build_session_registry(
    handle: &crate::session::SessionHandle,
    cwd: &Path,
    config: &omnicode_config::Config,
) -> (omnicode_tools::registry::Registry, Option<String>) {
    let roots = crate::plugins_runtime::skill_roots_with_dirs(
        handle.home(),
        cwd,
        &[],
        handle.trusted(),
        config,
        &handle.options.skills_dirs,
    );
    let (mut registry, listing) = match omnicode_skills::discover(&roots) {
        Ok(found) => {
            let skills = crate::policy_gate::filter_skills(config, found.skills);
            if skills.is_empty() {
                (omnicode_tools::builtins::registry(), None)
            } else {
                let catalog = std::sync::Arc::new(omnicode_skills::Catalog::new(skills));
                let listing =
                    catalog.model_listing(omnicode_skills::catalog::DEFAULT_PROMPT_BUDGET);
                (
                    omnicode_tools::builtins::registry_with_skills(catalog),
                    Some(listing).filter(|l| !l.trim().is_empty()),
                )
            }
        }
        _ => (omnicode_tools::builtins::registry(), None),
    };
    let web_search =
        crate::policy_gate::web_search_available(config, handle.options.web_search.as_ref());
    omnicode_tools::builtins::register_host_tools(
        &mut registry,
        web_search,
        handle.options.fetch_url.is_some(),
    );
    if crate::memory_runtime::settings_for(config, handle.home()).enabled {
        omnicode_tools::builtins::register_memory(&mut registry);
    }
    if !config.experimental.resolve_file_restore() {
        registry.remove("RestoreFile");
    }
    (registry, listing)
}

/// Apply `[loop_control]` limits (max steps, retry policy, loop guards) to an
/// agent config.
pub(crate) fn apply_loop_control(
    agent_config: &mut omnicode_agent::AgentConfig,
    config: &omnicode_config::Config,
) {
    let loop_control = config.loop_control.resolve();
    agent_config.max_steps = loop_control.max_steps;
    agent_config.retry = omnicode_agent::RetryPolicy {
        max_retries: loop_control.retry_max_retries,
        base_delay_ms: loop_control.retry_base_delay_ms,
        max_delay_ms: loop_control.retry_max_delay_ms,
        jitter: loop_control.retry_jitter,
    };
    agent_config.guards = omnicode_agent::GuardConfig {
        stall_guard: loop_control.stall_guard,
        stall_cap: loop_control.stall_cap,
        repeat_breaker: loop_control.repeat_breaker,
        repeat_reminder_cap: loop_control.repeat_reminder_cap,
        repeat_hard_cap: loop_control.repeat_hard_cap,
        text_loop_breaker: loop_control.text_loop_breaker,
        text_loop_window: loop_control.text_loop_window,
        text_loop_reminder_cap: loop_control.text_loop_reminder_cap,
        text_loop_hard_cap: loop_control.text_loop_hard_cap,
        max_output_tokens: loop_control.max_output_tokens,
    };
}

/// Attach cron, automation, memory, workspace and file-history context to an
/// agent config, returning the turn's snapshot recorder for finalization.
pub(crate) fn apply_ports(
    agent_config: &mut omnicode_agent::AgentConfig,
    handle: &crate::session::SessionHandle,
    config: &omnicode_config::Config,
    cwd: &Path,
) -> std::sync::Arc<omnicode_history::TurnRecorder> {
    crate::cron_runtime::apply_ports(agent_config, handle, config, cwd);
    crate::memory_runtime::apply_ports(agent_config, handle, config, cwd);
    let mut additional = crate::workspace::additional_dirs_trusted(config, cwd, handle.trusted());
    for dir in &handle.options.additional_dirs {
        if !additional.contains(dir) {
            additional.push(dir.clone());
        }
    }
    agent_config.additional_dirs = additional;
    crate::history_runtime::begin_turn(agent_config, handle, config, cwd)
}

/// Configure per-session hint cache, file cache, spill/session dirs, notify
/// flag and streaming tool-output sink on an agent config.
pub(crate) fn configure_session_runtime(
    agent_config: &mut omnicode_agent::AgentConfig,
    handle: &SessionHandle,
    cwd: &Path,
) {
    let hint_cache = handle.hint_cache.clone();
    crate::prompt_runtime::seed_hint_cache(&hint_cache, cwd);
    agent_config.hint_cache = Some(hint_cache);
    agent_config.file_cache = handle.file_cache.clone();
    agent_config.spill_dir = Some(omnicode_tools::spill::default_root(handle.home()));
    agent_config.session_dir = Some(handle.home().join("sessions").join(handle.id()));
    agent_config.notify_user = std::env::var("OMNICODE_NOTIFY_USER").ok().is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        )
    });
    let update_handle = handle.clone();
    agent_config.on_tool_output = Some(std::sync::Arc::new(move |call_id, update| {
        update_handle.emit_ephemeral(
            "tool_output",
            json!({
                "tool_call_id": call_id,
                "kind": update.kind,
                "text": update.text,
            }),
        );
    }));
}

/// Apply plan-mode flags from a finished turn, recording plan-mode notes.
pub(crate) fn apply_plan_mode_notes(
    handle: &SessionHandle,
    events: &[omnicode_agent::AgentEvent],
    recorded: &mut Vec<SdkEvent>,
) {
    let (plan_exited, plan_entered) = crate::runtime::plan_tool_flags(events);
    if plan_exited {
        handle.set_plan_mode_silent(false);
        if let Ok(note) =
            handle.append_event("note", json!({ "plan_mode": false, "plan_exited": true }))
        {
            recorded.push(note);
        }
    }
    if plan_entered {
        handle.set_plan_mode_silent(true);
        if let Ok(note) =
            handle.append_event("note", json!({ "plan_mode": true, "plan_entered": true }))
        {
            recorded.push(note);
        }
    }
}

/// Record end-of-turn compaction and file-history state into `recorded`.
pub(crate) fn finish_turn(
    history_turn: std::sync::Arc<omnicode_history::TurnRecorder>,
    handle: &SessionHandle,
    config: &omnicode_config::Config,
    result: &omnicode_agent::TurnResult,
    recorded: &mut Vec<SdkEvent>,
) {
    recorded.extend(crate::history_runtime::finish_turn(handle, history_turn));
    recorded.extend(crate::compaction_runtime::record_turn_compaction_state(
        handle, config, result,
    ));
}

/// Persist a reminder as a durable injected user row before delivery.
pub(crate) fn push_reminder(
    handle: &SessionHandle,
    source: &str,
    text: String,
) -> SdkResult<SdkEvent> {
    handle.append_event(
        "reminder_injected",
        json!({ "source": source, "text": text }),
    )
}

/// Run an async future from sync code, safe from current-thread or no runtime.
pub fn block_on<F: std::future::Future + Send>(fut: F) -> F::Output
where
    F::Output: Send,
{
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("runtime build");
                rt.block_on(fut)
            })
            .join()
            .expect("runtime thread panicked")
    })
}

/// Account a finished turn against an active goal; returns the goal event.
pub(crate) fn account_goal_turn(
    handle: &SessionHandle,
    goal_before: &Option<omnicode_tools::goal::GoalState>,
    result: &omnicode_agent::TurnResult,
) -> Option<SdkEvent> {
    let goal_before = goal_before.as_ref()?;
    if goal_before.status != omnicode_tools::goal::GoalStatus::Active {
        return None;
    }
    let records = handle.events().unwrap_or_default();
    let mut goal = crate::goal::goal_from_events(&records).unwrap_or_else(|| goal_before.clone());
    let updated = crate::goal::account_turn(
        &mut goal,
        &result.usage,
        omnicode_kernel::now_ms() as u64,
        result.outcome.as_str(),
    )?;
    handle.record_goal(&updated).ok()
}
