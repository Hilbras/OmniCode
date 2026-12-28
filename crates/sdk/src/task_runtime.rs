//! SDK wiring for background tasks (spec 0020a): shared per-session manager,
//! durable task events and background config facts.

use std::collections::BTreeMap;
use std::sync::Arc;

use omnicode_config::Config;
use omnicode_tasks::{TaskManager, TaskManagerConfig};
use omnicode_tools::TaskPort;
use serde_json::{Value, json};

use crate::events::SdkEvent;
use crate::session::SessionHandle;

pub use omnicode_tasks::notify;

/// Shared per-session task manager rooted at `<home>/sessions/<id>/tasks`.
pub(crate) fn task_manager_for(handle: &SessionHandle, config: &Config) -> Arc<TaskManager> {
    let resolved = config.background.resolve(handle.options.print_mode);
    let tasks_dir = handle
        .home()
        .join("sessions")
        .join(handle.id())
        .join("tasks");
    let event_handle = handle.clone();
    let hook_config = config.clone();
    let sink = Arc::new(move |kind: &str, payload: Value| {
        let _ = event_handle.append_event(kind, payload.clone());
        crate::hooks_runtime_turn::task_event_from_payload(
            &event_handle,
            &hook_config,
            kind,
            &payload,
        );
    });
    let cfg = TaskManagerConfig::new(tasks_dir)
        .with_session(handle.id())
        .with_agent("main")
        .with_max_running(resolved.max_running_tasks)
        .with_keep_alive(resolved.keep_alive_on_exit)
        .with_event_sink(sink);
    TaskManager::shared(cfg)
}

/// Add background/Bash facts to the agent's tool-context facts: auto-bg
/// switch, configured background timeout, and current turn id.
pub(crate) fn add_extra_facts(
    facts: &mut BTreeMap<String, Value>,
    config: &Config,
    events: &[SdkEvent],
    print_mode: bool,
) {
    let resolved = config.background.resolve(print_mode);
    facts.insert(
        "bash_auto_background".into(),
        json!(resolved.bash_auto_background_on_timeout),
    );
    facts.insert(
        "bash_bg_timeout_ms".into(),
        resolved
            .bash_task_timeout_ms
            .map(Value::from)
            .unwrap_or(Value::Null),
    );
    let turn = events
        .iter()
        .filter(|event| event.kind == "prompt_submitted")
        .count() as u64;
    facts.insert("turn_id".into(), json!(turn));
}

/// Public accessor for host surfaces (TUI `/tasks`, print-mode loop).
pub fn session_task_manager(handle: &SessionHandle, config: &Config) -> Arc<TaskManager> {
    task_manager_for(handle, config)
}

/// Build and append synthetic user messages for terminal tasks not yet
/// reported (WaitFor / TaskStop mark reported and suppress duplicates).
pub fn deliver_task_notifications(handle: &SessionHandle, manager: &TaskManager) -> Vec<SdkEvent> {
    let snapshots = manager.take_unreported_terminal();
    let mut events = Vec::new();
    for snapshot in snapshots {
        let text = omnicode_tasks::notify::build_task_notification(&snapshot);
        let payload = json!({
            "text": text,
            "synthetic": true,
            "source": "task",
            "task_id": snapshot.task_id,
            "status": snapshot.status.as_str(),
            "output_path": snapshot.output_path,
        });
        if let Ok(event) = handle.append_event("prompt_submitted", payload) {
            events.push(event);
        }
    }
    events
}

/// Deliver notifications only outside print mode (print loop drives turns).
pub(crate) fn deliver_if_enabled(handle: &SessionHandle, manager: &TaskManager) -> Vec<SdkEvent> {
    if handle.options.print_mode {
        Vec::new()
    } else {
        deliver_task_notifications(handle, manager)
    }
}

/// Append terminal-task notifications to a turn's event list (non-print mode).
pub(crate) fn extend_if_enabled(
    handle: &SessionHandle,
    manager: &TaskManager,
    events: &mut Vec<SdkEvent>,
) {
    if !handle.options.print_mode {
        events.extend(deliver_task_notifications(handle, manager));
    }
}

/// Stop one task in a session from a host surface (TUI `/tasks`) using the
/// shared manager when one is open, or an opened manager for restored records.
pub fn stop_session_task(
    home: &std::path::Path,
    session_id: &str,
    config: &Config,
    task_id: &str,
    reason: &str,
) -> bool {
    let resolved = config.background.resolve(false);
    let tasks_dir = home.join("sessions").join(session_id).join("tasks");
    let cfg = TaskManagerConfig::new(tasks_dir)
        .with_session(session_id)
        .with_agent("main")
        .with_max_running(resolved.max_running_tasks)
        .with_keep_alive(resolved.keep_alive_on_exit);
    let manager = TaskManager::shared(cfg);
    manager.stop_with_reason(task_id, Some(reason))
}
