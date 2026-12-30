//! Tool-context facts and tool-result side-channel notes for the batch
//! runner (todo + goal state), kept out of `turn_batch.rs` for size.

use std::collections::BTreeMap;
use std::sync::Arc;

use omnicode_tools::ToolContext;
use omnicode_tools::builtins::todo::{TodoItem, read_todo_items};
use omnicode_tools::goal::{GoalState, goal_from_value, goal_to_value};
use omnicode_tools::path_policy::PathPolicy;
use serde_json::{Value, json};

use crate::AgentConfig;

/// Build the per-call tool context: plan facts + todo list + current goal.
pub(crate) fn context_facts(
    config: &AgentConfig,
    todos: &[TodoItem],
    goal: Option<&GoalState>,
    path_policy: &Arc<PathPolicy>,
) -> ToolContext {
    let mut facts: BTreeMap<String, Value> = crate::plan::plan_facts(config);
    facts.insert(
        "todos".to_string(),
        json!(
            todos
                .iter()
                .map(|t| json!({"title": t.title, "status": t.status.as_str()}))
                .collect::<Vec<_>>()
        ),
    );
    // Goal tools read the current goal from `facts["goal"]`; the key is always
    // present (null when no goal) so the tools can tell a configured main
    // agent from a subagent.
    facts.insert(
        "goal".to_string(),
        goal.map(goal_to_value).unwrap_or(Value::Null),
    );
    if let Some(dir) = &config.session_dir {
        facts.insert("session_dir".to_string(), json!(dir.display().to_string()));
    }
    facts.insert(
        "notify_user".to_string(),
        json!(config.notify_user || notify_env_enabled()),
    );
    if !config.context_facts.is_null() {
        facts.insert("context_budget".to_string(), config.context_facts.clone());
    }
    for (key, value) in &config.extra_facts {
        facts.insert(key.clone(), value.clone());
    }
    ToolContext {
        session_id: String::new(),
        turn_id: 0,
        tool_call_id: String::new(),
        cwd: config.cwd.clone(),
        cancel: config.cancel.notify_handle(),
        on_update: config.on_tool_output.clone(),
        facts,
        ask_user: config.ask_user.clone(),
        path_policy: Some(path_policy.clone()),
        sandbox: config.shell_policy.as_ref().and_then(|s| s.sandbox.clone()),
        allowed_hosts: None,
        allowed_hosts_resolver: config.shell_policy.as_ref().map(|policy| {
            let policy = policy.clone();
            Arc::new(move |command: &str| policy.allowed_hosts_for(command))
                as omnicode_tools::context::AllowedHostsResolver
        }),
        egress_credentials: config.egress_credentials.clone(),
        hint_cache: config.hint_cache.clone(),
        file_cache: config.file_cache.clone(),
        spill_dir: config.spill_dir.clone(),
        task_port: config.task_port.clone(),
        memory_port: config.memory_port.clone(),
        cron_port: config.cron_port.clone(),
        automation_port: config.automation_port.clone(),
        history_port: config.history_port.clone(),
        search_port: config.search_port.clone(),
        lsp_port: config.lsp_port.clone(),
        media_port: config.media_port.clone(),
        notify_port: None,
        permission_port: None,
        web_search_port: config.web_search_port.clone(),
        fetch_url_port: config.fetch_url_port.clone(),
        subagent_port: config.subagent_port.clone(),
        swarm_port: config.swarm_port.clone(),
        steer_signal: config.steer.as_ref().map(|inbox| inbox.notify_handle()),
    }
}

/// Parse a `todo_updated` note into the new todo list.
pub(crate) fn parse_todo_note(note: &str) -> Option<Vec<TodoItem>> {
    let parsed: Value = serde_json::from_str(note).ok()?;
    if parsed.get("kind").and_then(|v| v.as_str()) != Some("todo_updated") {
        return None;
    }
    Some(read_todo_items(parsed.get("todos").unwrap_or(&Value::Null)))
}

/// Parse a `goal_updated` note: the new goal (explicit null clears) and the
/// acting party (`model` when the tool set it).
pub(crate) fn parse_goal_note(note: &str) -> Option<(Option<GoalState>, Option<String>)> {
    let parsed: Value = serde_json::from_str(note).ok()?;
    if parsed.get("kind").and_then(|v| v.as_str()) != Some("goal_updated") {
        return None;
    }
    let actor = parsed
        .get("actor")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    Some((parsed.get("goal").and_then(goal_from_value), actor))
}

/// Durable `todo_updated` event payload.
pub(crate) fn todo_event(todos: &[TodoItem]) -> crate::AgentEvent {
    crate::AgentEvent {
        kind: "todo_updated".into(),
        payload: json!({
            "todos": todos.iter().map(|t| json!({"title": t.title, "status": t.status.as_str()})).collect::<Vec<_>>(),
        }),
    }
}

/// Durable `goal_updated` event payload (actor defaults to `model` for tool
/// results).
pub(crate) fn goal_event(goal: Option<&GoalState>, actor: Option<&str>) -> crate::AgentEvent {
    crate::AgentEvent {
        kind: "goal_updated".into(),
        payload: json!({
            "goal": goal.map(goal_to_value).unwrap_or(Value::Null),
            "actor": actor.unwrap_or("model"),
        }),
    }
}

pub(crate) fn notify_env_enabled() -> bool {
    std::env::var("OMNICODE_NOTIFY_USER").ok().is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        )
    })
}

/// Parse a `notify_user` note into its message.
pub(crate) fn parse_notify_note(note: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(note).ok()?;
    if parsed.get("kind").and_then(|v| v.as_str()) != Some("notify_user") {
        return None;
    }
    parsed
        .get("message")
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

/// Parse a `record_saved` note into the record object.
pub(crate) fn parse_record_note(note: &str) -> Option<Value> {
    let parsed: Value = serde_json::from_str(note).ok()?;
    if parsed.get("kind").and_then(|v| v.as_str()) != Some("record_saved") {
        return None;
    }
    parsed.get("record").cloned()
}

/// Parse a `new_context_window_requested` note.
pub(crate) fn parse_new_context_window_note(note: &str) -> Option<Option<String>> {
    let parsed: Value = serde_json::from_str(note).ok()?;
    if parsed.get("kind").and_then(|v| v.as_str()) != Some("new_context_window_requested") {
        return None;
    }
    Some(
        parsed
            .get("instruction")
            .and_then(|v| v.as_str())
            .filter(|v| !v.is_empty())
            .map(str::to_string),
    )
}
