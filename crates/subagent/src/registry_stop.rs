//! Registry stop control and descendant stop-tree (spec 0019c).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use omnicode_agent::CancelToken;
use omnicode_tools::SubagentStopResult;

use crate::registry::AgentRegistry;
use crate::registry_state::{AgentStatus, Record};

impl AgentRegistry {
    pub fn stop(&self, agent_id: &str) -> Result<SubagentStopResult, String> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|e| format!("agent registry lock poisoned: {e}"))?;
        if !inner.records.contains_key(agent_id) {
            return Err(format!("unknown subagent '{agent_id}'"));
        }
        let targets = collect_descendants(&inner.records, agent_id);
        let any_running = targets.iter().any(|id| {
            inner
                .records
                .get(id)
                .is_some_and(|r| r.status == AgentStatus::Running)
        });
        if !any_running {
            let info = inner
                .records
                .get(agent_id)
                .map(Record::info)
                .unwrap_or_default();
            let result = inner
                .records
                .get(agent_id)
                .map(|r| r.result.clone())
                .unwrap_or_default();
            return Ok(SubagentStopResult {
                info,
                result,
                stopped: false,
            });
        }
        let mut cancels: Vec<CancelToken> = Vec::new();
        for id in &targets {
            if let Some(record) = inner.records.get_mut(id)
                && record.status == AgentStatus::Running
            {
                record.stop_requested = true;
                record.progress = "stopping".into();
                if let Some(cancel) = record.cancel.clone() {
                    cancels.push(cancel);
                }
            }
        }
        drop(inner);
        for cancel in cancels {
            cancel.cancel();
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut inner = self
            .inner
            .lock()
            .map_err(|e| format!("agent registry lock poisoned: {e}"))?;
        loop {
            let still_running = targets.iter().any(|id| {
                inner
                    .records
                    .get(id)
                    .is_some_and(|r| r.status == AgentStatus::Running)
            });
            if !still_running {
                break;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!(
                    "timed out waiting for subagent '{agent_id}' to stop"
                ));
            }
            let (guard, _) = match self.cv.wait_timeout(inner, remaining) {
                Ok(value) => value,
                Err(err) => err.into_inner(),
            };
            inner = guard;
        }
        let info = inner
            .records
            .get(agent_id)
            .map(Record::info)
            .unwrap_or_default();
        let result = inner
            .records
            .get(agent_id)
            .map(|r| r.result.clone())
            .unwrap_or_default();
        Ok(SubagentStopResult {
            info,
            result,
            stopped: true,
        })
    }
}

fn collect_descendants(records: &BTreeMap<String, Record>, root: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_string()];
    while let Some(id) = stack.pop() {
        if out.iter().any(|existing| existing == &id) {
            continue;
        }
        out.push(id.clone());
        if let Some(record) = records.get(&id) {
            for child in record.children.iter().rev() {
                stack.push(child.clone());
            }
        }
    }
    out
}
