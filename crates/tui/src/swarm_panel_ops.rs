//! Swarm panel operations split from the core state module: result-row apply,
//! whole-swarm fail/abort transitions, model display setters and animation
//! predicates.

use super::swarm_panel_model::{SwarmPhase, SwarmProgress};

impl SwarmProgress {
    pub(super) fn mark_swarm_failed(&mut self, text: Option<&str>, now_ms: u64) {
        self.force_failed = true;
        self.force_aborted = false;
        let indexes: Vec<u32> = self
            .members
            .iter()
            .filter(|member| !member.phase.is_terminal())
            .map(|member| member.index)
            .collect();
        for index in indexes {
            self.mark_failed_at(index, text, now_ms);
        }
    }

    pub(super) fn mark_active_cancelled(&mut self, now_ms: u64) {
        self.force_aborted = true;
        let indexes: Vec<u32> = self
            .members
            .iter()
            .filter(|member| !member.phase.is_terminal())
            .map(|member| member.index)
            .collect();
        for index in indexes {
            self.mark_cancelled_at(index, now_ms);
        }
    }

    /// Old `applyResult`: parse XML/legacy rows by member index; returns false
    /// when no status row parsed.
    pub fn apply_result_at(&mut self, output: &str, now_ms: u64) -> bool {
        let rows = super::swarm_panel_parse::parse_result_rows(output);
        if rows.is_empty() {
            return false;
        }
        self.force_aborted = false;
        for row in rows {
            self.ensure_member_count(row.index);
            let index = row.index as u32;
            match row.outcome.as_str() {
                "completed" => self.mark_completed_at(index, Some(&row.body), now_ms),
                "failed" => self.mark_failed_at(index, Some(&row.body), now_ms),
                "aborted" | "cancelled" => self.mark_cancelled_at(index, now_ms),
                _ => {}
            }
        }
        true
    }

    pub fn set_model_display(&mut self, model: &str) {
        if self.model.as_deref().unwrap_or("").is_empty() && !model.is_empty() {
            self.model = Some(model.to_string());
        }
    }

    pub fn set_effort_display(&mut self, effort: &str) {
        if self.effort.as_deref().unwrap_or("").is_empty() && !effort.is_empty() {
            self.effort = Some(effort.to_string());
        }
    }

    pub fn has_animated_members(&self, now_ms: u64) -> bool {
        // While the tool call is live the embedded moon spinner and running
        // cells advance on the panel frame timer (old `hasAnimatedMembers` +
        // `MoonLoader`'s own 120 ms requestRender).
        self.tool_active
            || self.members.iter().any(|member| {
                matches!(member.phase, SwarmPhase::Completed | SwarmPhase::Failed)
                    && member
                        .terminal_at_ms
                        .is_some_and(|at| now_ms.saturating_sub(at) < 360)
            })
    }
}
