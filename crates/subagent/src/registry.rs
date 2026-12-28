//! Live subagent registry: list/steer/stop control, stop-tree, heartbeats (0019c).

use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex};

use omnicode_agent::{CancelToken, SteerInbox};
use omnicode_session::SessionStore;
use omnicode_tools::SubagentInfo;

use crate::depth::AgentRole;

use crate::registry_load::ensure_loaded_inner;
pub use crate::registry_state::AgentStatus;
use crate::registry_state::{Inner, Record, now_ms, truncate_chars};

pub struct AgentRegistry {
    pub(crate) inner: Mutex<Inner>,
    pub(crate) cv: Condvar,
}

impl Default for AgentRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentRegistry {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                records: BTreeMap::new(),
            }),
            cv: Condvar::new(),
        }
    }

    /// Rebuild terminal states from the parent wire log when the registry is
    /// empty (restart / fresh runner over an existing session).
    pub fn ensure_loaded(
        &self,
        store: &Arc<Mutex<SessionStore>>,
        session_id: &str,
        parent_agent: &str,
    ) {
        let mut inner = match self.inner.lock() {
            Ok(guard) => guard,
            Err(e) => e.into_inner(),
        };
        ensure_loaded_inner(&mut inner, store, session_id, parent_agent);
    }

    pub fn active_count(&self) -> usize {
        self.inner
            .lock()
            .map(|inner| {
                inner
                    .records
                    .values()
                    .filter(|r| r.status == AgentStatus::Running)
                    .count()
            })
            .unwrap_or(0)
    }

    /// Register a new running child, enforcing the concurrency cap atomically.
    #[allow(clippy::too_many_arguments)]
    pub fn register_new(
        &self,
        agent_id: &str,
        subagent_type: &str,
        description: &str,
        parent_agent: &str,
        depth: u32,
        role: AgentRole,
        provider: &str,
        model: &str,
        goal: &str,
        transcript_path: Option<String>,
        cancel: CancelToken,
        steer: SteerInbox,
        max_concurrent_children: usize,
    ) -> Result<(), String> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|e| format!("agent registry lock poisoned: {e}"))?;
        let running = inner
            .records
            .values()
            .filter(|rec| rec.status == AgentStatus::Running)
            .count();
        if running >= max_concurrent_children {
            return Err(format!(
                "max_concurrent_children limit reached ({max_concurrent_children}); wait for a running subagent to finish"
            ));
        }
        if inner.records.contains_key(agent_id) {
            return Err(format!("subagent '{agent_id}' already exists"));
        }
        let now = now_ms();
        let record = Record {
            agent_id: agent_id.to_string(),
            subagent_type: subagent_type.to_string(),
            description: description.to_string(),
            parent_agent: parent_agent.to_string(),
            depth,
            role,
            status: AgentStatus::Running,
            provider: provider.to_string(),
            model: model.to_string(),
            goal: goal.to_string(),
            result: String::new(),
            error: None,
            children: Vec::new(),
            tool_count: 0,
            progress: "starting".into(),
            heartbeat_ms: now,
            started_ms: now,
            transcript_path,
            stop_requested: false,
            cancel: Some(cancel),
            steer: Some(steer),
        };
        inner.records.insert(agent_id.to_string(), record);
        if let Some(parent) = inner.records.get_mut(parent_agent)
            && !parent.children.iter().any(|c| c == agent_id)
        {
            parent.children.push(agent_id.to_string());
        }
        Ok(())
    }

    /// Mark a known finished child as running again for `resume`/`continue`.
    pub fn begin_resume(
        &self,
        agent_id: &str,
        description: Option<&str>,
        cancel: CancelToken,
        steer: SteerInbox,
        max_concurrent_children: usize,
    ) -> Result<(), String> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|e| format!("agent registry lock poisoned: {e}"))?;
        let running = inner
            .records
            .values()
            .filter(|rec| rec.status == AgentStatus::Running)
            .count();
        if running >= max_concurrent_children {
            return Err(format!(
                "max_concurrent_children limit reached ({max_concurrent_children}); wait for a running subagent to finish"
            ));
        }
        let record = inner
            .records
            .get_mut(agent_id)
            .ok_or_else(|| format!("unknown subagent '{agent_id}'"))?;
        if record.status == AgentStatus::Running {
            return Err(format!(
                "subagent '{agent_id}' is still running; use action='steer'"
            ));
        }
        record.status = AgentStatus::Running;
        if let Some(desc) = description {
            record.description = desc.to_string();
        }
        record.error = None;
        record.stop_requested = false;
        record.progress = "resumed".into();
        record.heartbeat_ms = now_ms();
        record.cancel = Some(cancel);
        record.steer = Some(steer);
        Ok(())
    }

    pub fn discard(&self, agent_id: &str) {
        if let Ok(mut inner) = self.inner.lock()
            && let Some(record) = inner.records.remove(agent_id)
            && let Some(parent) = inner.records.get_mut(&record.parent_agent)
        {
            parent.children.retain(|c| c != agent_id);
        }
    }

    pub fn complete(
        &self,
        agent_id: &str,
        status: AgentStatus,
        result: Option<String>,
        error: Option<String>,
    ) {
        if let Ok(mut inner) = self.inner.lock()
            && let Some(record) = inner.records.get_mut(agent_id)
        {
            record.status = status;
            if let Some(result) = result {
                record.result = result;
            }
            record.error = error.clone();
            record.progress = match status {
                AgentStatus::Running => record.progress.clone(),
                AgentStatus::Completed => "completed".into(),
                AgentStatus::Failed => error.unwrap_or_else(|| "failed".into()),
                AgentStatus::Stopped => "stopped".into(),
            };
            record.heartbeat_ms = now_ms();
            record.cancel = None;
            record.steer = None;
            drop(inner);
            self.cv.notify_all();
        }
    }

    pub fn heartbeat(&self, agent_id: &str, progress: Option<&str>, tool_call: bool) {
        if let Ok(mut inner) = self.inner.lock()
            && let Some(record) = inner.records.get_mut(agent_id)
        {
            record.heartbeat_ms = now_ms();
            if let Some(progress) = progress {
                record.progress = progress.to_string();
            }
            if tool_call {
                record.tool_count += 1;
            }
        }
    }

    pub fn role_depth(&self, agent_id: &str) -> Option<(AgentRole, u32)> {
        self.inner.lock().ok().and_then(|inner| {
            inner
                .records
                .get(agent_id)
                .map(|record| (record.role, record.depth))
        })
    }

    pub fn stop_requested(&self, agent_id: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|inner| inner.records.get(agent_id).map(|r| r.stop_requested))
            .unwrap_or(false)
    }

    pub fn status(&self, agent_id: &str) -> Option<AgentStatus> {
        self.inner
            .lock()
            .ok()
            .and_then(|inner| inner.records.get(agent_id).map(|r| r.status))
    }

    pub fn info(&self, agent_id: &str) -> Option<SubagentInfo> {
        self.inner
            .lock()
            .ok()
            .and_then(|inner| inner.records.get(agent_id).map(Record::info))
    }

    pub fn list(&self) -> Vec<SubagentInfo> {
        self.inner
            .lock()
            .map(|inner| inner.records.values().map(Record::info).collect())
            .unwrap_or_default()
    }

    pub fn steer(&self, agent_id: &str, message: &str) -> Result<SubagentInfo, String> {
        let text = message.trim();
        if text.is_empty() {
            return Err("message must not be empty.".into());
        }
        let mut inner = self
            .inner
            .lock()
            .map_err(|e| format!("agent registry lock poisoned: {e}"))?;
        let record = inner
            .records
            .get_mut(agent_id)
            .ok_or_else(|| format!("unknown subagent '{agent_id}'"))?;
        if record.status != AgentStatus::Running {
            return Err(format!(
                "subagent '{agent_id}' is not running (status: {}); use action='continue' to resume it",
                record.status.as_str()
            ));
        }
        let Some(inbox) = record.steer.as_ref() else {
            return Err(format!("subagent '{agent_id}' is not accepting steering"));
        };
        inbox.push(text);
        record.progress = format!("steer queued: {}", truncate_chars(text, 120));
        record.heartbeat_ms = now_ms();
        Ok(record.info())
    }
}
