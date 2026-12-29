//! Prompt turn execution: runs one agent turn with a prepared prompt event
//! (used by `run_prompt` and by crash recovery continuation).

use std::path::Path;
use std::sync::{Arc, Mutex};

use omnicode_agent::{AgentConfig, AgentEvent, SteerInbox, run_turn};
use omnicode_config::Config;
use omnicode_providers::Provider;
use serde_json::json;

use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::execution::ClaimGuard;
use crate::runtime::{PromptInteractions, TurnControl};
use crate::runtime_config::resolve_runtime;
use crate::runtime_helpers::block_on;
use crate::runtime_history::history_from_events;
use crate::runtime_hooks::ProviderHooks;
use crate::session::SessionHandle;

/// Inputs prepared before the turn body runs.
pub(crate) struct TurnInput {
    pub delivered_before: Vec<SdkEvent>,
    pub prompt_event: SdkEvent,
    pub hidden_prompt: bool,
}

/// Execute one prepared prompt turn. The caller owns the execution lease and
/// write-ahead claim; `claim` is released with the turn outcome.
pub(crate) fn execute_prompt_turn(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    text: &str,
    control: TurnControl<'_>,
    input: TurnInput,
    claim: ClaimGuard,
) -> SdkResult<crate::session::Turn> {
    let TurnControl {
        model_override,
        interactions,
        plan_mode,
        cancel,
    } = control;
    let PromptInteractions { approval, question } = interactions;
    let TurnInput {
        delivered_before,
        prompt_event,
        hidden_prompt,
    } = input;
    let task_manager = crate::task_runtime::session_task_manager(handle, config);
    let (hook_runner, mut hook_events, hook_blocked) =
        crate::hooks_runtime_turn::prepare_turn(handle, config, cwd, text);
    if hook_blocked {
        return crate::hooks_runtime_turn::blocked_turn(
            handle,
            delivered_before,
            prompt_event,
            hook_events,
        );
    }
    if let Some(event) =
        crate::hooks_runtime_turn::turn_started(handle, hook_runner.as_ref(), hidden_prompt, text)
    {
        hook_events.push(event);
    }
    let model_alias = model_override
        .map(|s| s.to_string())
        .unwrap_or_else(|| config.model.model.clone());
    let runtime = match resolve_runtime(config, handle.home(), &model_alias) {
        Ok(runtime) => runtime,
        Err(err) => {
            let _ = handle.append_event("note", json!({ "error": err.message, "phase": "config" }));
            return Err(err);
        }
    };
    let provider = Provider::new(runtime.provider.clone(), runtime.policy.clone())
        .map_err(|e| SdkError::config(e.to_string()))?
        .scoped("main");
    let swarm_settings =
        match crate::swarm_runtime::resolve_settings(config, handle.options.print_mode) {
            Ok(settings) => settings,
            Err(message) => return Err(crate::swarm_runtime::config_error(handle, message)),
        };

    // Tool registry (builtins + skills tool) and system-prompt skill listing.
    let (mut registry, skills_listing) =
        crate::runtime_helpers::build_session_registry(handle, cwd, config);
    let main_profile = crate::subagent_runtime::resolve_main_profile_or_note(handle, config, cwd)?;
    if let Some(profile) = &main_profile {
        crate::subagent_runtime::filter_registry_for_profile(&mut registry, profile);
    }
    // Auto-compaction before a turn when the context nears the window.
    let window = crate::compaction_runtime::window_tokens(config, handle.home(), &model_alias);
    let auto_compaction_events = crate::compaction_runtime::maybe_auto_compact_for(
        handle,
        config,
        cwd,
        window,
        &model_alias,
    );
    // Snapshot before injecting this turn's durable reminders.
    let prior_events = handle.events()?;
    // Date reminder: first turn of a session and whenever the UTC date changes
    // (events recorded before the current prompt are the reference).
    let before_turn: Vec<SdkEvent> = prior_events
        .iter()
        .filter(|e| e.seq < prompt_event.seq)
        .cloned()
        .collect();
    let now_u64 = omnicode_kernel::now_ms().max(0) as u64;
    let mut reminder_events: Vec<SdkEvent> = Vec::new();
    if let Some(reminder) = crate::prompt_runtime::date_reminder_for(&before_turn, now_u64) {
        reminder_events.push(crate::runtime_helpers::push_reminder(
            handle, "date", reminder,
        )?);
    }
    // Durable todo state + stale-todo reminder when due.
    let todos = crate::todo::items_from_events(&prior_events);
    if !todos.is_empty()
        && let Some(reminder) = crate::todo::todo_list_stale_reminder(&prior_events, &todos, true)
    {
        reminder_events.push(handle.append_event("note", crate::todo::reminder_note())?);
        reminder_events.push(crate::runtime_helpers::push_reminder(
            handle,
            "todo",
            crate::todo::wrap_system_reminder(&reminder),
        )?);
    }
    // Durable goal state: inject the active/paused/blocked reminder.
    let goal_before = crate::goal::goal_from_events(&prior_events);
    if let Some(goal) = goal_before.as_ref()
        && let Some(reminder) = crate::goal::reminder_for(goal, now_u64)
    {
        reminder_events.push(crate::runtime_helpers::push_reminder(
            handle,
            "goal",
            crate::todo::wrap_system_reminder(&reminder),
        )?);
    }
    // Swarm mode enter/exit context guidance (old `SwarmInjection`).
    if let Some(event) = crate::swarm_runtime::reminder_event(handle, &before_turn)? {
        reminder_events.push(event);
    }
    // Instructions as value deltas: commit one atomic baseline/delta event
    // before assembling the request for delivery (after reminders so the
    // chronological update notice follows the merged user row).
    let instruction_event = crate::instruction_delta::sync_before_delivery(
        handle,
        config,
        cwd,
        skills_listing.as_deref(),
    )?;
    let current_events = handle.events()?;
    let mut history = history_from_events(&current_events);
    let instruction_baseline = crate::instruction_delta::baseline_values(handle, &current_events)?;
    let plan_file = crate::plan::ensure_plan_dir(handle.home(), &handle.id()).ok();
    let mut agent_config = AgentConfig::new(cwd, &runtime.model);
    crate::runtime_helpers::apply_loop_control(&mut agent_config, config);
    agent_config.provider = runtime.provider.id.clone();
    agent_config.effort = Some(runtime.effort.clone()).filter(|s| !s.is_empty());
    agent_config.permission_mode = runtime.permission_mode.clone();
    agent_config.plan_mode = plan_mode;
    agent_config.plan_file = plan_file.clone();
    agent_config.hard_deny = config.permissions.hard_deny.clone();
    agent_config.home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    agent_config.session_approved = handle.session_approved_fingerprints();
    agent_config.todos = todos;
    agent_config.goal = goal_before.clone();
    let base_system = crate::memory_runtime::system_prompt_for(
        handle,
        config,
        cwd,
        &runtime.model,
        plan_mode,
        plan_file.as_deref(),
        skills_listing.as_deref(),
        instruction_baseline.as_ref(),
        text,
    )
    .system;
    agent_config.system = Some(match &main_profile {
        Some(profile) => crate::subagent_runtime::render_main_system(
            profile,
            &base_system,
            config,
            cwd,
            &runtime.model,
        ),
        None => base_system,
    });
    // Shell policy: dangerous-command guard, exec-policy file, sandbox.
    agent_config.shell_policy = Some(crate::shell_runtime::shell_policy_for(
        config,
        handle.home(),
    )?);
    agent_config.statement_policy = crate::policy_gate::policy(config);

    // Per-session AGENTS.md hints: skip files already in the startup prompt.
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
    agent_config.on_tool_output = Some(Arc::new(move |call_id, update| {
        update_handle.emit_ephemeral(
            "tool_output",
            json!({
                "tool_call_id": call_id,
                "kind": update.kind,
                "text": update.text,
            }),
        );
    }));

    agent_config.web_search_port =
        crate::policy_gate::web_search_port(config, handle.options.web_search.clone());
    agent_config.search_port = Some(crate::search::search_port(handle));
    agent_config.fetch_url_port = handle.options.fetch_url.clone();
    agent_config.context_facts = crate::runtime_helpers::context_budget_facts(
        &current_events,
        &history,
        agent_config.system.as_deref(),
        omnicode_agent::tool_specs(&registry),
        window,
    );
    agent_config.extra_facts = crate::subagent_runtime::subagent_extra_facts(config);
    crate::task_runtime::add_extra_facts(
        &mut agent_config.extra_facts,
        config,
        &current_events,
        handle.options.print_mode,
    );
    let swarm_mode_active =
        crate::swarm_runtime::apply_agent_config(&mut agent_config, handle, &swarm_settings);

    // Request projection: the model sees a projected clone of the history.
    agent_config.project_request = crate::compaction_runtime::request_projector(config, window);
    agent_config.ask_user = question.map(omnicode_tools::question::QuestionHook::from_callback);
    agent_config.cancel = cancel.clone();
    let steer = SteerInbox::new();
    agent_config.steer = Some(steer.clone());
    let subagent_runner = crate::subagent_runtime::build_subagent_runner(
        handle,
        config,
        cwd,
        &registry,
        &runtime,
        agent_config.system.as_deref().unwrap_or(""),
        approval.clone(),
        agent_config.shell_policy.clone(),
        cancel.clone(),
    )?;
    agent_config.subagent_port = Some(Arc::new(subagent_runner));
    agent_config.task_port = Some(task_manager.clone());
    agent_config.hooks = hook_runner.clone();
    crate::media_runtime::attach_turn(&mut agent_config, &mut registry, handle, &runtime);
    let hist = crate::runtime_helpers::apply_ports(&mut agent_config, handle, config, cwd);
    let appended: Arc<Mutex<Vec<SdkEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let hooks = ProviderHooks {
        provider,
        effort: agent_config.effort.clone(),
        approval,
        handle: handle.clone(),
        appended: appended.clone(),
    };
    let mut emits: Vec<AgentEvent> = Vec::new();
    handle.set_active_cancel(Some(cancel.clone()));
    handle.set_active_steer(Some(steer.clone()));
    // MCP servers are connected on the same short-lived runtime that runs the
    // turn: their stdio reader tasks live on that runtime, and the pool is
    // closed before it shuts down.
    let mut overflow_retried = false;
    let result = loop {
        let attempt = block_on(async {
            let mcp = match crate::mcp_bridge::attach_servers_with_config(
                handle.home(),
                cwd,
                config,
                &mut registry,
            )
            .await
            {
                Ok(conn) => Some(conn),
                Err(err) => {
                    let _ = handle
                        .append_event("note", json!({ "error": err.message, "phase": "mcp" }));
                    None
                }
            };
            if let Some(profile) = &main_profile {
                crate::subagent_runtime::filter_registry_for_profile(&mut registry, profile);
            }
            let result = run_turn(
                &agent_config,
                Arc::new(registry.clone()),
                &hooks,
                &mut history,
                &mut emits,
            )
            .await;
            if let Some(conn) = &mcp {
                conn.close().await;
            }
            result
        });
        if !overflow_retried
            && let Some(events) =
                crate::compaction_overflow::overflow_retry(handle, config, cwd, window, &attempt)
        {
            overflow_retried = true;
            if let Ok(mut slot) = appended.lock() {
                slot.extend(events);
            }
            history = history_from_events(&handle.events().unwrap_or_default());
            continue;
        }
        break attempt;
    };
    handle.clear_active_steer(&steer);
    handle.clear_active_cancel(&cancel);
    let release_outcome = match result.outcome {
        omnicode_agent::TurnOutcome::Cancelled => omnicode_session::claims::OUTCOME_INTERRUPTED,
        omnicode_agent::TurnOutcome::Completed => omnicode_session::claims::OUTCOME_SUCCESS,
        _ => omnicode_session::claims::OUTCOME_FAILURE,
    };
    let _ = claim.release(release_outcome);
    let hook_end_events = crate::hooks_runtime_turn::turn_end(
        handle,
        hook_runner.as_ref(),
        result.outcome,
        &result.events,
    );
    let (plan_exited, plan_entered) = crate::runtime::plan_tool_flags(&result.events);
    let mut recorded = appended.lock().map(|e| e.clone()).unwrap_or_default();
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
    // Old TurnEnded auto-exit: task/tool triggered swarms end with the turn.
    if let Some(exit) = crate::swarm_runtime::auto_exit_event(handle, &swarm_mode_active) {
        recorded.push(exit);
    }
    crate::runtime_helpers::finish_turn(hist, handle, config, &result, &mut recorded);
    // Aux-model title generation for the first real prompt (fail-open; no main-loop hooks).
    recorded.extend(crate::auxiliary::title_event(handle, config));
    // Account the finished turn against an active goal.
    if let Some(ev) = crate::runtime_helpers::account_goal_turn(handle, &goal_before, &result) {
        recorded.push(ev);
    }
    let mut events = delivered_before;
    events.push(prompt_event.clone());
    events.extend(hook_events);
    events.extend(auto_compaction_events);
    events.extend(reminder_events);
    if let Some(event) = instruction_event {
        events.push(event);
    }
    events.extend(recorded);
    events.extend(hook_end_events);
    // Directly-appended events (`prompt_steered`, swarm progress/mode) fold
    // into the turn result.
    crate::swarm_runtime::fold_turn_events(handle, prompt_event.seq, &mut events);
    crate::task_runtime::extend_if_enabled(handle, &task_manager, &mut events);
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
