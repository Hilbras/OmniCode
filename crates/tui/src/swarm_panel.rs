//! Live `Agent Swarm` progress panel state (old
//! `AgentSwarmProgressComponent` core transitions, spec 0038b).

use serde_json::Value;

use super::swarm_panel_estimator as est;
use super::swarm_panel_model::{
    MAX_LATEST_TEXT_CHARS, cap_chars, collapse_whitespace, latest_non_empty_line,
    normalize_completed_label, normalize_label,
};
pub use super::swarm_panel_model::{SwarmMember, SwarmPhase, SwarmProgress};

const RESUMED_ITEM_LABEL: &str = "(resumed)";

impl SwarmProgress {
    pub fn new(tool_call_id: &str, description: &str) -> Self {
        Self {
            tool_call_id: tool_call_id.to_string(),
            description: description.to_string(),
            model: None,
            effort: None,
            prompt_template: String::new(),
            streaming_args: String::new(),
            input_complete: false,
            items_started: false,
            tool_active: true,
            force_failed: false,
            force_aborted: false,
            members: Vec::new(),
        }
    }

    pub fn from_tool_args(tool_call_id: &str, args: &Value) -> Self {
        let description = args
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("");
        let mut panel = Self::new(tool_call_id, description);
        panel.update_args(args);
        panel.mark_input_complete();
        panel
    }

    /// Old `updateArgs`: description, prompt template, resume rows (`(resumed)`)
    /// before item rows, incremental member creation and item text updates.
    pub fn update_args(&mut self, args: &Value) {
        if let Some(description) = args.get("description").and_then(Value::as_str)
            && (!description.is_empty() || self.description.is_empty())
        {
            self.description = description.to_string();
        }
        if let Some(template) = args.get("prompt_template").and_then(Value::as_str)
            && (!template.is_empty() || self.prompt_template.is_empty())
        {
            self.prompt_template = template.to_string();
        }
        let mut rows: Vec<(Option<String>, bool)> = Vec::new();
        if let Some(map) = args.get("resume_agent_ids").and_then(Value::as_object) {
            for _ in map.keys() {
                rows.push((Some(RESUMED_ITEM_LABEL.to_string()), true));
            }
        }
        if let Some(items) = args.get("items").and_then(Value::as_array) {
            for item in items {
                if let Some(text) = item.as_str() {
                    rows.push((Some(text.to_string()), false));
                }
            }
        }
        if !rows.is_empty() {
            self.items_started = true;
        }
        self.ensure_member_count(rows.len());
        for (pos, (item, is_resume)) in rows.into_iter().enumerate() {
            let Some(member) = self.members.get_mut(pos) else {
                break;
            };
            member.is_resume = is_resume;
            if let Some(item) = item {
                member.item = Some(item);
            }
        }
    }

    /// Old `updateArgs(args, { streamingArguments })`: scan accumulated raw
    /// arguments for partial description / prompt template / items / resume
    /// keys and fill pending rows before the call is complete.
    pub fn apply_tool_call_delta(&mut self, arguments_part: &str) {
        self.tool_active = true;
        self.input_complete = false;
        self.streaming_args.push_str(arguments_part);
        let partial = super::swarm_panel_args::parse_streaming_args(&self.streaming_args);
        if let Some(description) = partial.description
            && (!description.is_empty() || self.description.is_empty())
        {
            self.description = description;
        }
        if let Some(template) = partial.prompt_template
            && (!template.is_empty() || self.prompt_template.is_empty())
        {
            self.prompt_template = template;
        }
        if partial.items_started {
            self.items_started = true;
        }
        let total = partial.resume_count + partial.items.len();
        if total > 0 {
            self.ensure_member_count(total);
        }
        let mut pos = 0usize;
        for _ in 0..partial.resume_count {
            if let Some(member) = self.members.get_mut(pos) {
                member.is_resume = true;
                if member.item.is_none() {
                    member.item = Some("(resumed)".to_string());
                }
            }
            pos += 1;
        }
        for item in partial.items {
            if let Some(member) = self.members.get_mut(pos) {
                member.item = Some(item);
            }
            pos += 1;
        }
    }

    /// Old `markInputComplete`: pending rows become queued and no longer show
    /// their item text in a text grid.
    pub fn mark_input_complete(&mut self) {
        if self.input_complete {
            return;
        }
        self.input_complete = true;
        for member in &mut self.members {
            if member.phase == SwarmPhase::Pending {
                member.phase = SwarmPhase::Queued;
            }
        }
    }

    pub fn mark_tool_call_ended(&mut self) {
        self.tool_active = false;
    }

    pub(super) fn ensure_member_count(&mut self, count: usize) {
        while self.members.len() < count {
            let index = self.members.len() as u32 + 1;
            let phase = if self.input_complete {
                SwarmPhase::Queued
            } else {
                SwarmPhase::Pending
            };
            let mut member = SwarmMember::new(index, None, false);
            member.phase = phase;
            self.members.push(member);
        }
    }

    pub(super) fn member_mut(&mut self, index: u32) -> Option<&mut SwarmMember> {
        self.ensure_member_count(index as usize);
        self.members.get_mut(index.saturating_sub(1) as usize)
    }

    fn member_index_by_agent(&self, agent_id: &str) -> Option<usize> {
        self.members
            .iter()
            .position(|member| member.agent_id.as_deref() == Some(agent_id))
    }

    /// Old `findMemberForSubagent`: existing agent id, structured swarm index,
    /// first unassigned member, else append a new member.
    pub(super) fn member_index_for_subagent(
        &mut self,
        agent_id: &str,
        swarm_index: Option<u32>,
    ) -> usize {
        if let Some(pos) = self.member_index_by_agent(agent_id) {
            return pos;
        }
        if let Some(index) = swarm_index.filter(|index| *index > 0) {
            self.ensure_member_count(index as usize);
            return index as usize - 1;
        }
        if let Some(pos) = self.members.iter().position(|m| m.agent_id.is_none()) {
            return pos;
        }
        self.ensure_member_count(self.members.len() + 1);
        self.members.len() - 1
    }

    pub(super) fn assign_member_agent_id(&mut self, pos: usize, agent_id: &str) {
        if let Some(member) = self.members.get_mut(pos) {
            member.agent_id = Some(agent_id.to_string());
            if member.phase == SwarmPhase::Pending {
                member.phase = SwarmPhase::Queued;
            }
        }
    }

    pub(super) fn mark_started_at(&mut self, index: u32, now_ms: u64) {
        if let Some(member) = self.member_mut(index) {
            est::mark_started(member, now_ms);
        }
    }

    pub(super) fn mark_queued_at(&mut self, index: u32, now_ms: u64) {
        if let Some(member) = self.member_mut(index) {
            member.phase = SwarmPhase::Suspended;
            est::mark_queued(member, now_ms);
        }
    }

    pub(super) fn record_tool_call_at(
        &mut self,
        index: u32,
        tool_call_id: &str,
        now_ms: u64,
    ) -> bool {
        let Some(member) = self.member_mut(index) else {
            return false;
        };
        est::record_tool_call(member, tool_call_id, now_ms)
    }

    pub(super) fn mark_completed_at(&mut self, index: u32, text: Option<&str>, now_ms: u64) {
        let Some(member) = self.member_mut(index) else {
            return;
        };
        if member.phase != SwarmPhase::Completed {
            est::finish_terminal(member, now_ms);
        }
        let normalized = text
            .and_then(normalize_completed_label)
            .or_else(|| normalize_completed_label(&latest_non_empty_line(&member.latest_text)));
        if normalized.is_some() {
            member.completed_text = normalized;
        }
        member.phase = SwarmPhase::Completed;
        member.latest_text.clear();
        member.failure_text = None;
        member.cancelled_label = None;
    }

    pub(super) fn mark_failed_at(&mut self, index: u32, text: Option<&str>, now_ms: u64) {
        let Some(member) = self.member_mut(index) else {
            return;
        };
        if member.phase != SwarmPhase::Failed {
            est::finish_terminal(member, now_ms);
        }
        if let Some(normalized) = text.and_then(normalize_label) {
            member.failure_text = Some(normalized);
        }
        member.phase = SwarmPhase::Failed;
        member.latest_text.clear();
        member.completed_text = None;
        member.cancelled_label = None;
    }

    pub(super) fn mark_cancelled_at(&mut self, index: u32, now_ms: u64) {
        let Some(member) = self.member_mut(index) else {
            return;
        };
        let previous = member.phase;
        if previous.is_terminal() {
            // old markActiveCancelled skips terminal members; applyResult
            // still cancels terminal rows to `Aborted.`
            member.cancelled_label = Some("Aborted.".to_string());
            member.phase = SwarmPhase::Cancelled;
            member.latest_text.clear();
            member.completed_text = None;
            member.failure_text = None;
            return;
        }
        est::finish_terminal(member, now_ms);
        let label = match previous {
            SwarmPhase::Pending | SwarmPhase::Queued | SwarmPhase::Suspended => {
                "Cancelled.".to_string()
            }
            SwarmPhase::Running => {
                let latest = latest_non_empty_line(&member.latest_text);
                cap_chars(&member.running_label_with(&latest), 400)
            }
            _ => "Aborted.".to_string(),
        };
        member.cancelled_label = Some(label);
        member.phase = SwarmPhase::Cancelled;
        member.latest_text.clear();
        member.completed_text = None;
        member.failure_text = None;
    }

    pub(super) fn mark_agent_completed(&mut self, agent_id: &str, text: Option<&str>, now_ms: u64) {
        if let Some(pos) = self.member_index_by_agent(agent_id) {
            self.mark_completed_at(pos as u32 + 1, text, now_ms);
        }
    }

    pub(super) fn mark_agent_failed(&mut self, agent_id: &str, text: Option<&str>, now_ms: u64) {
        if let Some(pos) = self.member_index_by_agent(agent_id) {
            self.mark_failed_at(pos as u32 + 1, text, now_ms);
        }
    }

    pub(super) fn mark_agent_cancelled(&mut self, agent_id: &str, now_ms: u64) {
        if let Some(pos) = self.member_index_by_agent(agent_id) {
            self.mark_cancelled_at(pos as u32 + 1, now_ms);
        }
    }

    pub(super) fn record_agent_tool_call(
        &mut self,
        agent_id: &str,
        tool_call_id: &str,
        now_ms: u64,
    ) -> bool {
        let Some(pos) = self.member_index_by_agent(agent_id) else {
            return false;
        };
        self.record_tool_call_at(pos as u32 + 1, tool_call_id, now_ms)
    }

    pub(super) fn append_agent_delta(&mut self, agent_id: &str, delta: &str, now_ms: u64) {
        let Some(pos) = self.member_index_by_agent(agent_id) else {
            return;
        };
        let Some(member) = self.members.get_mut(pos) else {
            return;
        };
        if delta.is_empty() {
            return;
        }
        est::start_work(member, now_ms);
        if member.ticks == 0 {
            member.ticks = 1;
        }
        member.latest_text.push_str(delta);
        let count = member.latest_text.chars().count();
        if count > MAX_LATEST_TEXT_CHARS {
            member.latest_text = member
                .latest_text
                .chars()
                .skip(count - MAX_LATEST_TEXT_CHARS)
                .collect();
        }
    }
}

impl SwarmMember {
    fn running_label_with(&self, latest_line: &str) -> String {
        if !latest_line.is_empty() {
            return latest_line.to_string();
        }
        let item = collapse_whitespace(self.item.as_deref().unwrap_or(""));
        if item.is_empty() {
            "Running".to_string()
        } else {
            item
        }
    }
}
