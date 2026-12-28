//! Registry state types and snapshot conversion.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use omnicode_agent::{CancelToken, SteerInbox};
use omnicode_tools::SubagentInfo;

use crate::depth::AgentRole;
use crate::events;

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        text.chars().take(max).collect()
    } else {
        text.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    Running,
    Completed,
    Failed,
    Stopped,
}

impl AgentStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            AgentStatus::Running => "running",
            AgentStatus::Completed => "completed",
            AgentStatus::Failed => "failed",
            AgentStatus::Stopped => "stopped",
        }
    }
}

pub(crate) struct Record {
    pub(crate) agent_id: String,
    pub(crate) subagent_type: String,
    pub(crate) description: String,
    pub(crate) parent_agent: String,
    pub(crate) depth: u32,
    pub(crate) role: AgentRole,
    pub(crate) status: AgentStatus,
    pub(crate) provider: String,
    pub(crate) model: String,
    pub(crate) goal: String,
    pub(crate) result: String,
    pub(crate) error: Option<String>,
    pub(crate) children: Vec<String>,
    pub(crate) tool_count: u64,
    pub(crate) progress: String,
    pub(crate) heartbeat_ms: i64,
    pub(crate) started_ms: i64,
    pub(crate) transcript_path: Option<String>,
    pub(crate) stop_requested: bool,
    pub(crate) cancel: Option<CancelToken>,
    pub(crate) steer: Option<SteerInbox>,
}

impl Record {
    pub(crate) fn info(&self) -> SubagentInfo {
        SubagentInfo {
            agent_id: self.agent_id.clone(),
            subagent_type: self.subagent_type.clone(),
            description: self.description.clone(),
            parent_agent: self.parent_agent.clone(),
            depth: self.depth,
            role: self.role.as_str().to_string(),
            status: self.status.as_str().to_string(),
            provider: self.provider.clone(),
            model: self.model.clone(),
            goal: truncate_chars(&self.goal, 2000),
            result_preview: events::preview(&truncate_chars(&self.result, 2000)),
            error: self.error.clone(),
            children: self.children.clone(),
            tool_count: self.tool_count,
            progress: self.progress.clone(),
            heartbeat_ms: self.heartbeat_ms,
            started_ms: self.started_ms,
            transcript_path: self.transcript_path.clone(),
        }
    }
}

pub(crate) struct Inner {
    pub(crate) records: BTreeMap<String, Record>,
}
