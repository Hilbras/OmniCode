//! Durable swarm mode state, enter/exit reminders and turn-end auto-exit
//! (old `SwarmModeService` + `SwarmInjection`, spec 0038b).

use std::collections::BTreeSet;

use serde_json::json;

use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

pub const SWARM_MODE_ENTER: &str = "swarm_mode_enter";
pub const SWARM_MODE_EXIT: &str = "swarm_mode_exit";

pub const ENTER_REMINDER: &str = r#"## Swarm Mode

You are now in "agent swarm" mode. The user may send tasks that require a large number of parallel subagents.

## Workflow

You do not need to use TodoList to record this workflow.

1. First, you may need to do a small amount of exploratory work before deciding how to divide the task across subagents. You may not need subagents during this exploratory phase.

2. After exploring, if you are convinced no subagent is needed to complete the task, tell the user why and wait for further instructions; otherwise, continue with the appropriate delegation.

3. Once you have enough context, do not handle the main work yourself. Use AgentSwarm with a `prompt_template` containing the `{{item}}` placeholder and an `items` array for the requested or appropriate number of subagents, partitioning the problem so each item gives one subagent a distinct part of the work. Pass `subagent_type` when the whole swarm should use a non-default subagent profile.

## Coordination

- Give each subagent a distinct scope of work.
- Avoid duplicating work across subagents.
- Avoid assigning conflicting changes or responsibilities to different subagents.
- Remember that subagents have your full capabilities. Do not overload their prompts with excessive detail; only describe the necessary background and each subagent's specific task.
- Unless the user explicitly specifies a lower limit, do not try to conserve the number of agents. AgentSwarm supports up to 128 subagents and queues launches automatically, so decompose work as finely as possible while keeping subagent responsibilities non-conflicting; combine tasks only when they are genuinely inseparable. If the subagents only need to read, inspect, or report back without making changes, their scopes may overlap slightly."#;

pub const EXIT_REMINDER: &str = r#"## Swarm Mode Ended

Swarm Mode has ended. You are no longer required to follow the Swarm Mode workflow.

The user's next request is likely to be a regular request that does not need AgentSwarm. If the request still benefits from parallel subagents, you may call the AgentSwarm tool, but decide from the new request itself rather than the ended Swarm Mode workflow."#;

/// Active swarm trigger (`manual` | `task` | `tool`) from durable events.
pub fn trigger_from_events(events: &[SdkEvent]) -> Option<String> {
    for event in events.iter().rev() {
        match event.kind.as_str() {
            SWARM_MODE_ENTER => {
                return event
                    .payload
                    .get("trigger")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .or_else(|| Some("manual".into()));
            }
            SWARM_MODE_EXIT => return None,
            _ => {}
        }
    }
    None
}

fn swarm_reminder_state(event: &SdkEvent) -> Option<&str> {
    if event.kind != "reminder_injected" {
        return None;
    }
    if event.payload.get("source").and_then(|v| v.as_str()) != Some("swarm_mode") {
        return None;
    }
    event.payload.get("swarm_state").and_then(|v| v.as_str())
}

fn is_context_event(kind: &str) -> bool {
    matches!(
        kind,
        "prompt_submitted"
            | "prompt_steered"
            | "steer_delivered"
            | "assistant_message"
            | "tool_result"
            | "instructions_updated"
            | "compaction_applied"
    )
}

/// Active enter reminders that old `publishTrailingRemoval` would have popped:
/// the reminder was the latest context message when swarm mode exited.
pub fn popped_active_reminders(events: &[SdkEvent]) -> BTreeSet<u64> {
    let mut popped = BTreeSet::new();
    let mut active_reminder: Option<u64> = None;
    let mut last_context_seq = 0u64;
    for event in events {
        if let Some(state) = swarm_reminder_state(event) {
            if state == "active" {
                active_reminder = Some(event.seq);
            }
            continue;
        }
        if is_context_event(&event.kind) {
            last_context_seq = event.seq;
        }
        if event.kind == SWARM_MODE_EXIT {
            if let Some(seq) = active_reminder.take()
                && seq > last_context_seq
            {
                popped.insert(seq);
            }
            active_reminder = None;
        }
    }
    popped
}

/// What reminder (if any) must be injected before the next model step.
/// Returns `(swarm_state, reminder_text)`.
pub fn reminder_plan(events: &[SdkEvent]) -> Option<(&'static str, &'static str)> {
    let trigger = trigger_from_events(events);
    let active = trigger.as_deref().is_some_and(|trigger| trigger != "tool");
    let popped = popped_active_reminders(events);
    let last_state = events
        .iter()
        .rev()
        .filter_map(|event| swarm_reminder_state(event).map(|state| (event.seq, state)))
        .find(|(seq, _)| !popped.contains(seq))
        .map(|(_, state)| state);
    match (active, last_state) {
        (true, Some("active")) => None,
        (true, _) => Some(("active", ENTER_REMINDER)),
        (false, Some("active")) => Some(("inactive", EXIT_REMINDER)),
        (false, _) => None,
    }
}

impl SessionHandle {
    /// Persist `swarm_mode_enter` / `swarm_mode_exit` (idempotent, matching
    /// old `SwarmModeService.enter/exit`).
    pub fn set_swarm_mode(&self, enabled: bool, trigger: &str) -> SdkResult<Option<SdkEvent>> {
        let current = self.swarm_mode_trigger();
        if enabled {
            if !matches!(trigger, "manual" | "task" | "tool") {
                return Err(SdkError::config(format!(
                    "invalid swarm trigger '{trigger}' (use manual, task, or tool)"
                )));
            }
            if current.is_some() {
                return Ok(None);
            }
            Ok(Some(self.append_event(
                SWARM_MODE_ENTER,
                json!({ "trigger": trigger }),
            )?))
        } else {
            if current.is_none() {
                return Ok(None);
            }
            Ok(Some(self.append_event(SWARM_MODE_EXIT, json!({}))?))
        }
    }

    /// Current durable swarm trigger, if active.
    pub fn swarm_mode_trigger(&self) -> Option<String> {
        let events = self.events().ok()?;
        trigger_from_events(&events)
    }

    /// Exit swarm mode when its trigger is one-shot (`task` or `tool`).
    /// Called by the runtime on every turn end (old `TurnEnded` auto-exit).
    pub fn auto_exit_swarm_mode(&self) -> SdkResult<Option<SdkEvent>> {
        match self.swarm_mode_trigger().as_deref() {
            Some("task") | Some("tool") => self.set_swarm_mode(false, "manual"),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    use crate::harness::HarnessOptions;
    use omnicode_session::SessionStore;

    fn event(seq: u64, kind: &str, payload: serde_json::Value) -> SdkEvent {
        SdkEvent {
            seq,
            kind: kind.into(),
            ts: 0,
            session_id: "s".into(),
            agent_id: "main".into(),
            payload,
            hash: String::new(),
        }
    }

    fn reminder(seq: u64, state: &str) -> SdkEvent {
        event(
            seq,
            "reminder_injected",
            json!({ "source": "swarm_mode", "swarm_state": state, "text": "x" }),
        )
    }

    #[test]
    fn trigger_replay_and_reminder_plan() {
        let enter = event(1, SWARM_MODE_ENTER, json!({"trigger":"manual"}));
        assert_eq!(
            trigger_from_events(std::slice::from_ref(&enter)).as_deref(),
            Some("manual")
        );
        let exit = event(2, SWARM_MODE_EXIT, json!({}));
        assert!(trigger_from_events(&[enter.clone(), exit.clone()]).is_none());

        // Enter guidance once per active state.
        let events = vec![enter.clone(), reminder(2, "active")];
        assert!(reminder_plan(&events).is_none());
        assert_eq!(
            reminder_plan(std::slice::from_ref(&enter)).unwrap().0,
            "active"
        );

        // Tool trigger never injects reminders.
        let tool = event(1, SWARM_MODE_ENTER, json!({"trigger":"tool"}));
        assert!(reminder_plan(&[tool]).is_none());

        // Trailing enter guidance is popped on exit (no exit reminder).
        let trailing = vec![enter.clone(), reminder(2, "active"), exit.clone()];
        assert!(popped_active_reminders(&trailing).contains(&2));
        assert!(reminder_plan(&trailing).is_none());

        // Non-trailing enter guidance stays and gets an exit reminder.
        let non_trailing = vec![
            enter,
            reminder(2, "active"),
            event(3, "prompt_submitted", json!({"text":"next"})),
            exit,
        ];
        assert!(popped_active_reminders(&non_trailing).is_empty());
        let plan = reminder_plan(&non_trailing).unwrap();
        assert_eq!(plan.0, "inactive");
        assert!(plan.1.contains("Swarm Mode has ended."));
    }

    #[test]
    fn session_mode_events_are_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let work = dir.path().join("work");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let store = SessionStore::open(&home).unwrap();
        let meta = store.create_in("test", &work.to_string_lossy()).unwrap();
        let handle = SessionHandle::new(
            Arc::new(Mutex::new(store)),
            meta,
            HarnessOptions::new(&home).with_cwd(&work),
        );
        assert!(handle.set_swarm_mode(true, "task").unwrap().is_some());
        assert!(handle.set_swarm_mode(true, "task").unwrap().is_none());
        assert_eq!(handle.swarm_mode_trigger().as_deref(), Some("task"));
        assert!(handle.auto_exit_swarm_mode().unwrap().is_some());
        assert!(handle.swarm_mode_trigger().is_none());
        assert!(handle.set_swarm_mode(true, "bad").is_err());
    }
}
