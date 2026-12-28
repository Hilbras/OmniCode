//! SessionHandle goal lifecycle: create / pause / resume / cancel / budget,
//! recorded as durable `goal_set` / `goal_updated` events.

use std::sync::atomic::{AtomicU64, Ordering};

use omnicode_tools::goal::{
    GoalActor, GoalBudgetLimits, GoalState, GoalStatus, MAX_GOAL_OBJECTIVE_LENGTH,
    goal_event_payload_actor,
};

use crate::errors::{ErrorCategory, SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

fn goal_error(code: &str, message: impl Into<String>) -> SdkError {
    SdkError::new(code, ErrorCategory::Runtime, message)
}

fn next_goal_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let ms = omnicode_kernel::now_ms() as u64;
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    format!("goal-{ms:x}-{n}")
}

impl SessionHandle {
    /// Current goal rebuilt from the session's durable goal events. Completes
    /// return the completed goal (with its terminal reason); `None` means no
    /// goal has ever been set for this session.
    pub fn goal(&self) -> SdkResult<Option<GoalState>> {
        Ok(crate::goal::goal_from_events(&self.events()?))
    }

    /// Whether the current goal is live (`active`, `paused`, or `blocked`).
    pub fn has_live_goal(&self) -> SdkResult<bool> {
        Ok(self.goal()?.is_some_and(|g| g.status.is_live()))
    }

    /// Create a new goal (`goal_set`). Refuses when a live goal exists unless
    /// `replace` is true.
    pub fn create_goal(
        &self,
        objective: &str,
        completion_criterion: Option<&str>,
        replace: bool,
    ) -> SdkResult<GoalState> {
        let objective = objective.trim();
        if objective.is_empty() {
            return Err(goal_error(
                "goal.objective_empty",
                "Goal objective cannot be empty",
            ));
        }
        if objective.chars().count() > MAX_GOAL_OBJECTIVE_LENGTH {
            return Err(goal_error(
                "goal.objective_too_long",
                format!(
                    "Goal objective cannot exceed {MAX_GOAL_OBJECTIVE_LENGTH} characters. Put long content in a file and reference the file path."
                ),
            ));
        }
        if let Some(existing) = self.goal()?
            && existing.status.is_live()
            && !replace
        {
            return Err(goal_error(
                "goal.already_exists",
                "A goal already exists; use replace to start a new one",
            ));
        }
        let now = omnicode_kernel::now_ms() as u64;
        let mut state = GoalState::new(next_goal_id(), objective)
            .with_criterion(completion_criterion.map(str::to_string));
        state.wall_clock_resumed_at = Some(now);
        self.append_event(
            "goal_set",
            goal_event_payload_actor(Some(&state), GoalActor::User),
        )?;
        Ok(state)
    }

    /// Pause an active goal. A paused goal is returned unchanged.
    pub fn pause_goal(&self, reason: Option<&str>) -> SdkResult<GoalState> {
        let Some(mut goal) = self.goal()? else {
            return Err(goal_error("goal.not_found", "No goal found"));
        };
        if goal.status == GoalStatus::Paused {
            return Ok(goal);
        }
        if goal.status != GoalStatus::Active {
            return Err(goal_error(
                "goal.status_invalid",
                format!("Cannot pause a goal in status \"{}\"", goal.status.as_str()),
            ));
        }
        let now = omnicode_kernel::now_ms() as u64;
        goal.set_status(
            GoalStatus::Paused,
            reason.map(str::to_string),
            now,
            GoalActor::User,
        );
        self.append_event(
            "goal_updated",
            goal_event_payload_actor(Some(&goal), GoalActor::User),
        )?;
        Ok(goal)
    }

    /// Resume a paused or blocked goal. An active goal is returned unchanged.
    pub fn resume_goal(&self) -> SdkResult<GoalState> {
        let Some(mut goal) = self.goal()? else {
            return Err(goal_error("goal.not_found", "No goal found"));
        };
        if goal.status == GoalStatus::Active {
            return Ok(goal);
        }
        if goal.status != GoalStatus::Paused && goal.status != GoalStatus::Blocked {
            return Err(goal_error(
                "goal.not_resumable",
                format!(
                    "Cannot resume a goal in status \"{}\"",
                    goal.status.as_str()
                ),
            ));
        }
        let now = omnicode_kernel::now_ms() as u64;
        goal.set_status(GoalStatus::Active, None, now, GoalActor::User);
        self.append_event(
            "goal_updated",
            goal_event_payload_actor(Some(&goal), GoalActor::User),
        )?;
        Ok(goal)
    }

    /// Mark an active goal blocked (runtime budget stop / model-CLI path).
    pub fn block_goal(&self, reason: &str) -> SdkResult<GoalState> {
        let Some(mut goal) = self.goal()? else {
            return Err(goal_error("goal.not_found", "No goal found"));
        };
        if !goal.status.is_live() {
            return Err(goal_error(
                "goal.status_invalid",
                format!("Cannot block a goal in status \"{}\"", goal.status.as_str()),
            ));
        }
        let now = omnicode_kernel::now_ms() as u64;
        goal.set_status(
            GoalStatus::Blocked,
            Some(reason.to_string()),
            now,
            GoalActor::Runtime,
        );
        self.append_event(
            "goal_updated",
            goal_event_payload_actor(Some(&goal), GoalActor::Runtime),
        )?;
        Ok(goal)
    }

    /// Cancel (clear) the current goal. Returns the cleared state, or `None`
    /// when there was no goal.
    pub fn cancel_goal(&self) -> SdkResult<Option<GoalState>> {
        let Some(goal) = self.goal()? else {
            return Ok(None);
        };
        if !goal.status.is_live() {
            return Ok(None);
        }
        self.append_event(
            "goal_updated",
            goal_event_payload_actor(None, GoalActor::User),
        )?;
        Ok(Some(goal))
    }

    /// Set hard budget limits on the current goal.
    pub fn set_goal_budget(&self, limits: GoalBudgetLimits) -> SdkResult<GoalState> {
        let Some(mut goal) = self.goal()? else {
            return Err(goal_error("goal.not_found", "No goal found"));
        };
        let now = omnicode_kernel::now_ms() as u64;
        let over = goal.set_budget_limits(limits.clone(), now);
        if over {
            let reason = format!(
                "Blocked after goal budget reached ({})",
                budget_summary(&goal.budget_report(now))
            );
            goal.set_status(GoalStatus::Blocked, Some(reason), now, GoalActor::Runtime);
        }
        self.append_event(
            "goal_updated",
            goal_event_payload_actor(Some(&goal), GoalActor::User),
        )?;
        Ok(goal)
    }

    /// Append a goal state update event (used by the runtime after turn
    /// accounting).
    pub fn record_goal(&self, goal: &GoalState) -> SdkResult<SdkEvent> {
        self.append_event(
            "goal_updated",
            goal_event_payload_actor(Some(goal), GoalActor::Runtime),
        )
    }

    /// Clear a goal without error when one exists (used by `/goal cancel`).
    pub fn clear_goal(&self) -> SdkResult<bool> {
        Ok(self.cancel_goal()?.is_some())
    }

    /// Mark the next prompt as hidden (goal continuation prompts are model-facing
    /// only and never shown in the transcript).
    pub fn set_hidden_next_prompt(&self, hidden: bool) {
        if let Ok(mut slot) = self.hidden_next_prompt.lock() {
            *slot = hidden;
        }
    }

    /// Consume the hidden-next-prompt flag.
    pub fn take_hidden_next_prompt(&self) -> bool {
        self.hidden_next_prompt
            .lock()
            .map(|mut slot| std::mem::take(&mut *slot))
            .unwrap_or(false)
    }
}

fn budget_summary(report: &omnicode_tools::goal::GoalBudgetReport) -> String {
    let mut parts = Vec::new();
    if report.turn_budget_reached {
        parts.push("turns".to_string());
    }
    if report.token_budget_reached {
        parts.push("tokens".to_string());
    }
    if report.wall_clock_budget_reached {
        parts.push("wall clock".to_string());
    }
    parts.join(", ")
}
