//! SDK host adapter for swarm mode: tools `SwarmPort`, runtime settings,
//! reminders, turn-end auto-exit and direct-event folding.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use omnicode_agent::AgentConfig;
use omnicode_config::Config;
use omnicode_tools::SwarmPort;
use serde_json::json;

use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

pub struct HostSwarmPort {
    handle: SessionHandle,
    active: Arc<AtomicBool>,
}

impl HostSwarmPort {
    pub fn new(handle: SessionHandle, active: Arc<AtomicBool>) -> Self {
        Self { handle, active }
    }
}

impl SwarmPort for HostSwarmPort {
    fn enter_tool_mode(&self) -> Result<(), String> {
        self.handle
            .set_swarm_mode(true, "tool")
            .map_err(|e| e.message)?;
        self.active.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn record_event(&self, kind: &str, payload: serde_json::Value) -> Result<(), String> {
        self.handle
            .append_event(kind, payload)
            .map(|_| ())
            .map_err(|e| e.message)
    }
}

/// Resolved `[swarm]` settings for one turn (invalid env fails fast).
pub struct SwarmRuntimeSettings {
    pub timeout_ms: Option<u64>,
    pub max_concurrency: Option<usize>,
}

pub fn resolve_settings(config: &Config, print_mode: bool) -> Result<SwarmRuntimeSettings, String> {
    let timeout_ms = config.swarm.resolve_timeout_ms(print_mode);
    let max_concurrency = config.swarm.resolve_max_concurrency()?;
    Ok(SwarmRuntimeSettings {
        timeout_ms,
        max_concurrency,
    })
}

/// Inject swarm facts, active flag and the host event port into the loop config.
pub fn apply_agent_config(
    agent_config: &mut AgentConfig,
    handle: &SessionHandle,
    settings: &SwarmRuntimeSettings,
) -> Arc<AtomicBool> {
    agent_config
        .extra_facts
        .insert("swarm_timeout_ms".into(), json!(settings.timeout_ms));
    agent_config.extra_facts.insert(
        "swarm_max_concurrency".into(),
        json!(settings.max_concurrency),
    );
    let active_trigger = handle.swarm_mode_trigger();
    let active = Arc::new(AtomicBool::new(
        active_trigger
            .as_deref()
            .is_some_and(|trigger| trigger != "tool"),
    ));
    agent_config.swarm_mode = active.clone();
    agent_config.swarm_port = Some(Arc::new(HostSwarmPort::new(handle.clone(), active.clone())));
    active
}

/// Inject the swarm enter/exit reminder for this turn when due.
pub fn reminder_event(
    handle: &SessionHandle,
    before_turn: &[SdkEvent],
) -> SdkResult<Option<SdkEvent>> {
    let Some((state, text)) = crate::session_swarm::reminder_plan(before_turn) else {
        return Ok(None);
    };
    Ok(Some(handle.append_event(
        "reminder_injected",
        json!({
            "source": "swarm_mode",
            "swarm_state": state,
            "text": crate::todo::wrap_system_reminder(text),
        }),
    )?))
}

/// Auto-exit task/tool swarm mode at turn end (old `TurnEnded`).
pub fn auto_exit_event(handle: &SessionHandle, active: &AtomicBool) -> Option<SdkEvent> {
    let exit = handle.auto_exit_swarm_mode().ok().flatten()?;
    active.store(false, Ordering::SeqCst);
    Some(exit)
}

/// Fold events appended directly by tools/ports after the prompt into the
/// turn result (`prompt_steered` + durable swarm events).
pub fn fold_turn_events(handle: &SessionHandle, prompt_seq: u64, events: &mut Vec<SdkEvent>) {
    let Ok(all) = handle.events() else {
        return;
    };
    for ev in all {
        let folded = ev.kind == "prompt_steered"
            || matches!(
                ev.kind.as_str(),
                "swarm_mode_enter"
                    | "swarm_mode_exit"
                    | "swarm_started"
                    | "swarm_item"
                    | "swarm_completed"
            );
        if ev.seq > prompt_seq && folded && !events.iter().any(|e| e.seq == ev.seq) {
            events.push(ev);
        }
    }
}

/// Map a config error to an SDK config error after recording the phase note.
pub fn config_error(handle: &SessionHandle, message: String) -> SdkError {
    let _ = handle.append_event("note", json!({ "error": message, "phase": "config" }));
    SdkError::config(message)
}
