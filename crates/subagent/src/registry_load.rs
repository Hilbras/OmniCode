//! Registry rebuild from durable parent wire events.

use std::sync::{Arc, Mutex};

use omnicode_protocol::EventRecord;
use omnicode_session::SessionStore;

use crate::depth::AgentRole;
use crate::events;
use crate::registry_state::{AgentStatus, Inner, Record};

pub(crate) fn ensure_loaded_inner(
    inner: &mut Inner,
    store: &Arc<Mutex<SessionStore>>,
    session_id: &str,
    parent_agent: &str,
) {
    if !inner.records.is_empty() {
        return;
    }
    let records = store
        .lock()
        .ok()
        .and_then(|s| s.records(session_id, parent_agent).ok())
        .unwrap_or_default();
    for record in &records {
        apply_event_to_record(inner, record);
    }
    if let Ok(s) = store.lock()
        && let Ok(records) = s.records(session_id, parent_agent)
    {
        for record in &records {
            if record.kind == events::AGENT_SPAWNED
                && let Some(id) = record.payload.get("agent_id").and_then(|v| v.as_str())
            {
                let transcript = s
                    .home()
                    .join("sessions")
                    .join(session_id)
                    .join("agents")
                    .join(id)
                    .join("wire.jsonl");
                if let Some(rec) = inner.records.get_mut(id) {
                    rec.transcript_path = Some(transcript.display().to_string());
                }
            }
        }
    }
}

fn apply_event_to_record(inner: &mut Inner, event: &EventRecord) {
    let Some(agent_id) = event.payload.get("agent_id").and_then(|v| v.as_str()) else {
        return;
    };
    match event.kind.as_str() {
        events::AGENT_SPAWNED => {
            let subagent_type = event
                .payload
                .get("subagent_type")
                .and_then(|v| v.as_str())
                .unwrap_or("coder")
                .to_string();
            let description = event
                .payload
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let parent_agent = event
                .payload
                .get("parent_agent")
                .and_then(|v| v.as_str())
                .unwrap_or("main")
                .to_string();
            let depth = event
                .payload
                .get("depth")
                .and_then(|v| v.as_u64())
                .unwrap_or(1) as u32;
            let role = match event.payload.get("role").and_then(|v| v.as_str()) {
                Some("orchestrator") => AgentRole::Orchestrator,
                _ => AgentRole::Leaf,
            };
            let provider = event
                .payload
                .get("model")
                .and_then(|m| m.get("provider"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let model = event
                .payload
                .get("model")
                .and_then(|m| m.get("model"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let record = Record {
                agent_id: agent_id.to_string(),
                subagent_type,
                description,
                parent_agent: parent_agent.clone(),
                depth,
                role,
                status: AgentStatus::Running,
                provider,
                model,
                goal: String::new(),
                result: String::new(),
                error: None,
                children: Vec::new(),
                tool_count: 0,
                progress: "restored".into(),
                heartbeat_ms: event.ts,
                started_ms: event.ts,
                transcript_path: None,
                stop_requested: false,
                cancel: None,
                steer: None,
            };
            inner.records.insert(agent_id.to_string(), record);
            if let Some(parent) = inner.records.get_mut(&parent_agent)
                && !parent.children.iter().any(|c| c == agent_id)
            {
                parent.children.push(agent_id.to_string());
            }
        }
        events::AGENT_COMPLETED => {
            if let Some(record) = inner.records.get_mut(agent_id) {
                record.status = AgentStatus::Completed;
                record.result = event
                    .payload
                    .get("result_preview")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                record.progress = "completed".into();
            }
        }
        events::AGENT_FAILED => {
            if let Some(record) = inner.records.get_mut(agent_id) {
                record.status = AgentStatus::Failed;
                record.error = event
                    .payload
                    .get("error")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                record.progress = "failed".into();
            }
        }
        _ => {}
    }
}
