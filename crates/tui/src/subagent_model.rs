//! Subagent card model: durable identity/status + live child activity
//! (streaming text/thinking, sub-tool calls, timestamps, bound model).

use serde_json::Value;

use crate::transcript::SubagentStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentToolStatus {
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamTone {
    Text,
    Thinking,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentToolActivity {
    pub id: String,
    pub name: String,
    pub key_arg: Option<String>,
    pub status: SubagentToolStatus,
    pub output: String,
}

/// One projected subagent card (`agent_spawned` / `agent_completed` / `agent_failed`),
/// with live child activity matching the old single/group Agent cards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentCard {
    pub agent_id: String,
    pub subagent_type: String,
    pub description: String,
    pub role: String,
    pub depth: u32,
    pub status: SubagentStatus,
    pub summary: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub activity_text: String,
    pub thinking_text: String,
    pub stream_tone: StreamTone,
    pub tools: Vec<SubagentToolActivity>,
    pub started_at_ms: Option<u64>,
    pub ended_at_ms: Option<u64>,
    pub tokens: Option<u64>,
}

impl SubagentCard {
    pub fn from_spawn_payload(payload: &Value) -> Option<Self> {
        let agent_id = payload.get("agent_id")?.as_str()?.to_string();
        let subagent_type = payload
            .get("subagent_type")
            .and_then(Value::as_str)
            .unwrap_or("coder")
            .to_string();
        let description = payload
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let role = payload
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("leaf")
            .to_string();
        let depth = payload.get("depth").and_then(Value::as_u64).unwrap_or(1) as u32;
        let (model, effort) = model_metadata(payload);
        Some(Self {
            agent_id,
            subagent_type,
            description,
            role,
            depth,
            status: SubagentStatus::Running,
            summary: String::new(),
            model,
            effort,
            activity_text: String::new(),
            thinking_text: String::new(),
            stream_tone: StreamTone::Text,
            tools: Vec::new(),
            started_at_ms: None,
            ended_at_ms: None,
            tokens: None,
        })
    }

    pub fn from_completion_payload(payload: &Value) -> Option<Self> {
        let agent_id = payload.get("agent_id")?.as_str()?.to_string();
        let stopped = payload
            .get("stopped")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let (model, effort) = model_metadata(payload);
        Some(Self {
            agent_id,
            subagent_type: payload
                .get("subagent_type")
                .and_then(Value::as_str)
                .unwrap_or("coder")
                .to_string(),
            description: payload
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            role: "leaf".into(),
            depth: 1,
            status: if stopped {
                SubagentStatus::Stopped
            } else {
                SubagentStatus::Completed
            },
            summary: payload
                .get("result_preview")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            model,
            effort,
            activity_text: String::new(),
            thinking_text: String::new(),
            stream_tone: StreamTone::Text,
            tools: Vec::new(),
            started_at_ms: None,
            ended_at_ms: None,
            tokens: usage_tokens(payload),
        })
    }

    pub fn from_failure_payload(payload: &Value) -> Option<Self> {
        let agent_id = payload.get("agent_id")?.as_str()?.to_string();
        let (model, effort) = model_metadata(payload);
        Some(Self {
            agent_id,
            subagent_type: payload
                .get("subagent_type")
                .and_then(Value::as_str)
                .unwrap_or("coder")
                .to_string(),
            description: payload
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            role: "leaf".into(),
            depth: 1,
            status: SubagentStatus::Failed,
            summary: payload
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            model,
            effort,
            activity_text: String::new(),
            thinking_text: String::new(),
            stream_tone: StreamTone::Text,
            tools: Vec::new(),
            started_at_ms: None,
            ended_at_ms: None,
            tokens: None,
        })
    }

    pub fn apply_spawn_at(&mut self, payload: &Value, now_ms: u64) {
        if let Some(kind) = payload.get("subagent_type").and_then(Value::as_str) {
            self.subagent_type = kind.to_string();
        }
        if let Some(description) = payload.get("description").and_then(Value::as_str) {
            self.description = description.to_string();
        }
        if let Some(role) = payload.get("role").and_then(Value::as_str) {
            self.role = role.to_string();
        }
        if let Some(depth) = payload.get("depth").and_then(Value::as_u64) {
            self.depth = depth as u32;
        }
        let (model, effort) = model_metadata(payload);
        if model.is_some() {
            self.model = model;
        }
        if effort.is_some() {
            self.effort = effort;
        }
        self.status = SubagentStatus::Running;
        self.summary.clear();
        self.activity_text.clear();
        self.thinking_text.clear();
        self.stream_tone = StreamTone::Text;
        self.tools.clear();
        self.started_at_ms = Some(now_ms);
        self.ended_at_ms = None;
        self.tokens = None;
    }

    pub fn apply_completed_at(&mut self, payload: &Value, now_ms: u64) {
        let stopped = payload
            .get("stopped")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.status = if stopped {
            SubagentStatus::Stopped
        } else {
            SubagentStatus::Completed
        };
        self.summary = payload
            .get("result_preview")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        self.ended_at_ms = Some(now_ms);
        if let Some(tokens) = usage_tokens(payload) {
            self.tokens = Some(tokens);
        }
    }

    pub fn apply_failed_at(&mut self, payload: &Value, now_ms: u64) {
        self.status = SubagentStatus::Failed;
        self.summary = payload
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        self.ended_at_ms = Some(now_ms);
    }
}

fn model_metadata(payload: &Value) -> (Option<String>, Option<String>) {
    let Some(model) = payload.get("model") else {
        return (None, None);
    };
    if let Some(name) = model.as_str() {
        return ((!name.is_empty()).then(|| name.to_string()), None);
    }
    let name = model
        .get("model")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .map(str::to_string);
    let effort = model
        .get("effort")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|effort| !matches!(*effort, "" | "off" | "on"))
        .map(str::to_string);
    (name, effort)
}

fn usage_tokens(payload: &Value) -> Option<u64> {
    let usage = payload.get("usage")?.as_object()?;
    let get = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
    let total = get("input_tokens")
        + get("output_tokens")
        + get("cache_read_tokens")
        + get("cache_write_tokens");
    (total > 0).then_some(total)
}
