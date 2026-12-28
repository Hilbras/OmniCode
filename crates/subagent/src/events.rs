//! Durable subagent events in the parent log: `agent_spawned`,
//! `agent_completed`, `agent_failed` (spec 0019b).

use std::sync::{Arc, Mutex};

use omnicode_protocol::EventRecord;
use omnicode_session::SessionStore;
use serde_json::{Value, json};

use crate::pool::ModelBinding;

pub const AGENT_SPAWNED: &str = "agent_spawned";
pub const AGENT_COMPLETED: &str = "agent_completed";
pub const AGENT_FAILED: &str = "agent_failed";
pub const RESULT_PREVIEW_CHARS: usize = 2000;

/// Format the synthetic user message delivered for a background handoff.
pub fn synthetic_result_message(agent_id: &str, result: &str) -> String {
    format!("[{agent_id}] {result}")
}

pub fn preview(result: &str) -> String {
    let mut out: String = result.chars().take(RESULT_PREVIEW_CHARS).collect();
    if result.chars().count() > RESULT_PREVIEW_CHARS {
        out.push_str("\n...(truncated)");
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_payload(
    agent_id: &str,
    subagent_type: &str,
    description: &str,
    parent_agent: &str,
    binding: &ModelBinding,
    resumed: bool,
    depth: u32,
    role: &str,
    parent_tool_call_id: Option<&str>,
    swarm_index: Option<u32>,
    swarm_item: Option<&str>,
) -> Value {
    let mut payload = json!({
        "agent_id": agent_id,
        "subagent_type": subagent_type,
        "description": description,
        "parent_agent": parent_agent,
        "model": {
            "provider": binding.provider,
            "model": binding.model,
            "effort": binding.effort,
        },
        "resumed": resumed,
        "depth": depth,
        "role": role,
    });
    if let Some(call_id) = parent_tool_call_id {
        payload["parent_tool_call_id"] = json!(call_id);
    }
    if let Some(index) = swarm_index {
        payload["swarm_index"] = json!(index);
    }
    if let Some(item) = swarm_item {
        payload["swarm_item"] = json!(item);
    }
    payload
}

pub fn completed_payload(
    agent_id: &str,
    subagent_type: &str,
    description: &str,
    parent_agent: &str,
    result: &str,
    usage: Option<Value>,
) -> Value {
    json!({
        "agent_id": agent_id,
        "subagent_type": subagent_type,
        "description": description,
        "parent_agent": parent_agent,
        "result_preview": preview(result),
        "result_chars": result.chars().count(),
        "usage": usage.unwrap_or(Value::Null),
    })
}

pub fn failed_payload(
    agent_id: &str,
    subagent_type: &str,
    description: &str,
    parent_agent: &str,
    error: &str,
) -> Value {
    json!({
        "agent_id": agent_id,
        "subagent_type": subagent_type,
        "description": description,
        "parent_agent": parent_agent,
        "error": error,
    })
}

/// Live delivery hook for parent-agent events appended by a subagent runner:
/// the SDK host forwards the appended record to live UI subscribers (the
/// record was already persisted by `append_event`).
pub type ParentEventSink = Arc<dyn Fn(&EventRecord) + Send + Sync>;

/// Append a durable event to any agent's log in the session store.
pub fn append_event(
    store: &Arc<Mutex<SessionStore>>,
    session_id: &str,
    agent_id: &str,
    kind: &str,
    payload: Value,
) -> Result<EventRecord, String> {
    let store = store
        .lock()
        .map_err(|e| format!("session store lock poisoned: {e}"))?;
    store
        .append_agent_event(session_id, agent_id, kind, payload)
        .map_err(|e| e.to_string())
}

/// Append a parent-agent event and notify the optional live sink after it is
/// persisted, so UI subscribers see `agent_spawned/completed/failed` in order
/// with swarm events (old engine dispatched these through `IEventDispatcher`).
pub fn append_parent_event(
    store: &Arc<Mutex<SessionStore>>,
    session_id: &str,
    parent_agent: &str,
    sink: Option<&ParentEventSink>,
    kind: &str,
    payload: Value,
) -> Result<EventRecord, String> {
    let record = append_event(store, session_id, parent_agent, kind, payload)?;
    if let Some(sink) = sink {
        sink(&record);
    }
    Ok(record)
}

/// Spawn metadata recovered from the parent log for `resume`.
#[derive(Debug, Clone)]
pub struct SpawnRecord {
    pub subagent_type: String,
    pub binding: ModelBinding,
}

/// Find the latest `agent_spawned` record for `agent_id` in `parent_agent`'s
/// log (used to recover type/model on resume).
pub fn find_spawn(
    store: &Arc<Mutex<SessionStore>>,
    session_id: &str,
    parent_agent: &str,
    agent_id: &str,
) -> Result<Option<SpawnRecord>, String> {
    let store = store
        .lock()
        .map_err(|e| format!("session store lock poisoned: {e}"))?;
    let records = store
        .records(session_id, parent_agent)
        .map_err(|e| e.to_string())?;
    Ok(records
        .iter()
        .rev()
        .filter(|r| r.kind == AGENT_SPAWNED)
        .find(|r| r.payload.get("agent_id").and_then(|v| v.as_str()) == Some(agent_id))
        .and_then(spawn_from_payload))
}

fn spawn_from_payload(record: &EventRecord) -> Option<SpawnRecord> {
    let subagent_type = record
        .payload
        .get("subagent_type")
        .and_then(|v| v.as_str())?
        .to_string();
    let model = record.payload.get("model")?;
    let provider = model.get("provider").and_then(|v| v.as_str())?.to_string();
    let model_name = model.get("model").and_then(|v| v.as_str())?.to_string();
    let effort = model
        .get("effort")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    Some(SpawnRecord {
        subagent_type,
        binding: ModelBinding::new(provider, model_name, effort),
    })
}
