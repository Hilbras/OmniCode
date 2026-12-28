//! Durable swarm/subagent event adapters feeding `SwarmProgress` (old
//! `handleAgentSwarm*` / `handleForegroundSubagent*` routing).

use omnicode_sdk::events::SdkEvent;
use serde_json::Value;

use super::swarm_panel_model::{SwarmPhase, SwarmProgress};

const RESUMED_ITEM_LABEL: &str = "(resumed)";

impl SwarmProgress {
    pub(super) fn apply_started(&mut self, payload: &Value) {
        if let Some(description) = payload.get("description").and_then(Value::as_str)
            && !description.trim().is_empty()
        {
            self.description = description.to_string();
        }
        self.input_complete = true;
        self.tool_active = true;
        if let Some(total) = payload.get("total").and_then(Value::as_u64) {
            self.ensure_member_count(total as usize);
        }
        if let Some(members) = payload.get("members").and_then(Value::as_array) {
            for member in members {
                let Some(index) = member.get("index").and_then(Value::as_u64) else {
                    continue;
                };
                let index = index as u32;
                self.ensure_member_count(index as usize);
                let is_resume = member.get("kind").and_then(Value::as_str) == Some("resume");
                let item = member.get("item").and_then(Value::as_str);
                let agent_id = member.get("agent_id").and_then(Value::as_str);
                let Some(entry) = self.members.get_mut(index.saturating_sub(1) as usize) else {
                    continue;
                };
                if is_resume {
                    entry.is_resume = true;
                    if entry.item.is_none() {
                        entry.item = Some(RESUMED_ITEM_LABEL.to_string());
                    }
                } else if let Some(item) = item
                    && entry.item.is_none()
                {
                    entry.item = Some(item.to_string());
                }
                if entry.phase == SwarmPhase::Pending {
                    entry.phase = SwarmPhase::Queued;
                }
                if let Some(agent_id) = agent_id
                    && entry.agent_id.is_none()
                {
                    entry.agent_id = Some(agent_id.to_string());
                }
            }
        }
    }

    pub(super) fn apply_item(&mut self, payload: &Value) {
        let Some(index) = payload.get("index").and_then(Value::as_u64) else {
            return;
        };
        let index = index as u32;
        let now = crate::now_ms();
        let state = payload
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("running")
            .to_string();
        let item = payload.get("item").and_then(Value::as_str);
        let agent_id = payload.get("agent_id").and_then(Value::as_str);
        let error = payload.get("error").and_then(Value::as_str);
        let preview = payload.get("result_preview").and_then(Value::as_str);
        self.ensure_member_count(index as usize);
        if let Some(entry) = self.members.get_mut(index.saturating_sub(1) as usize) {
            if let Some(item) = item
                && !entry.is_resume
                && entry.item.is_none()
            {
                entry.item = Some(item.to_string());
            }
            if let Some(agent_id) = agent_id {
                entry.agent_id = Some(agent_id.to_string());
            }
        }
        match state.as_str() {
            "running" | "started" => {
                if self
                    .members
                    .get(index.saturating_sub(1) as usize)
                    .is_some_and(|member| !member.phase.is_terminal())
                {
                    self.mark_started_at(index, now);
                }
            }
            "suspended" | "rate_limited" => self.mark_queued_at(index, now),
            "completed" => self.mark_completed_at(index, preview, now),
            "failed" => self.mark_failed_at(index, error, now),
            "aborted" | "cancelled" | "canceled" => self.mark_cancelled_at(index, now),
            "pending" | "queued" => {
                if let Some(member) = self.members.get_mut(index.saturating_sub(1) as usize)
                    && member.phase == SwarmPhase::Pending
                {
                    member.phase = SwarmPhase::Queued;
                }
            }
            _ => {}
        }
    }

    pub(super) fn apply_completed(&mut self, _payload: &Value) {
        // Old panel derives terminal status from the per-member lifecycle
        // events/result rows; there is no direct swarm-completed transition.
    }

    /// Route one `agent_spawned/completed/failed` event into this panel.
    pub(super) fn apply_agent_event(&mut self, event: &SdkEvent) -> bool {
        match event.kind.as_str() {
            "agent_spawned" => {
                let Some(agent_id) = event.payload.get("agent_id").and_then(Value::as_str) else {
                    return false;
                };
                let swarm_index = event
                    .payload
                    .get("swarm_index")
                    .and_then(Value::as_u64)
                    .map(|value| value as u32);
                let pos = self.member_index_for_subagent(agent_id, swarm_index);
                self.assign_member_agent_id(pos, agent_id);
                if let Some(member) = self.members.get_mut(pos) {
                    let swarm_item = event.payload.get("swarm_item").and_then(Value::as_str);
                    if let Some(item) = swarm_item
                        && !member.is_resume
                        && member.item.is_none()
                    {
                        member.item = Some(item.to_string());
                    }
                }
                self.apply_model_metadata(&event.payload);
                true
            }
            "agent_completed" => {
                let Some(agent_id) = event.payload.get("agent_id").and_then(Value::as_str) else {
                    return false;
                };
                let stopped = event
                    .payload
                    .get("stopped")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let now = crate::now_ms();
                if stopped {
                    self.mark_agent_cancelled(agent_id, now);
                } else {
                    let preview = event.payload.get("result_preview").and_then(Value::as_str);
                    self.mark_agent_completed(agent_id, preview, now);
                }
                true
            }
            "agent_failed" => {
                let Some(agent_id) = event.payload.get("agent_id").and_then(Value::as_str) else {
                    return false;
                };
                let error = event
                    .payload
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("failed");
                let now = crate::now_ms();
                if is_user_cancelled_error(error) {
                    self.mark_agent_cancelled(agent_id, now);
                } else {
                    self.mark_agent_failed(agent_id, Some(error), now);
                }
                true
            }
            _ => false,
        }
    }

    fn apply_model_metadata(&mut self, payload: &Value) {
        let Some(model) = payload.get("model") else {
            return;
        };
        if let Some(name) = model.as_str() {
            self.set_model_display(name);
        } else {
            if let Some(name) = model.get("model").and_then(Value::as_str) {
                self.set_model_display(name);
            }
            if let Some(effort) = model.get("effort").and_then(Value::as_str)
                && !matches!(effort.trim(), "" | "off" | "on")
            {
                self.set_effort_display(effort.trim());
            }
        }
    }

    /// Old `handleAgentSwarmToolResult`: cancelled error -> active cancelled;
    /// other error -> apply result rows else swarm failed; success -> apply
    /// result rows.
    pub(super) fn apply_tool_result(&mut self, output: &str, is_error: bool) {
        let now = crate::now_ms();
        self.mark_tool_call_ended();
        if is_error && is_user_cancelled_error(output) {
            self.mark_active_cancelled(now);
            return;
        }
        let applied = self.apply_result_at(output, now);
        if is_error && !applied {
            self.mark_swarm_failed(Some(output), now);
        }
    }
}

fn is_user_cancelled_error(error: &str) -> bool {
    let trimmed = error.trim();
    if matches!(
        trimmed,
        "Aborted by the user" | "The user manually interrupted this subagent batch."
    ) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower == "subagent cancelled" || lower.contains("aborted by the user")
}
