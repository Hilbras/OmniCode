//! Goal state helpers for the SDK runtime: rebuild the current goal from the
//! durable `goal_set` / `goal_updated` events, account turn usage, enforce
//! hard budgets, and build the active/paused/blocked reminders.

use omnicode_providers::Usage;
use omnicode_tools::goal::{
    GoalState, GoalStatus, active_reminder, blocked_reminder, goal_from_payload, paused_reminder,
};

use crate::events::SdkEvent;

/// Latest goal from the session's durable goal events.
pub fn goal_from_events(events: &[SdkEvent]) -> Option<GoalState> {
    let mut goal: Option<GoalState> = None;
    for event in events {
        match event.kind.as_str() {
            "goal_set" | "goal_updated" => {
                goal = goal_from_payload(&event.payload);
            }
            _ => {}
        }
    }
    goal
}

/// Account one finished turn against the active goal: increment turns and
/// tokens, settle the wall clock, and mark the goal blocked when a hard budget
/// is reached. Returns the updated goal when it changed.
pub fn account_turn(
    goal: &mut GoalState,
    usage: &Usage,
    now_ms: u64,
    outcome: &str,
) -> Option<GoalState> {
    if goal.status != GoalStatus::Active {
        return None;
    }
    let tokens = usage.input_tokens + usage.output_tokens + usage.cache_read_tokens;
    goal.account_turn(tokens, now_ms);
    let report = goal.budget_report(now_ms);
    if report.over_budget {
        let mut parts = Vec::new();
        if report.turn_budget_reached {
            parts.push(format!("turns {}", goal.turns_used));
        }
        if report.token_budget_reached {
            parts.push(format!("tokens {}", goal.tokens_used));
        }
        if report.wall_clock_budget_reached {
            parts.push(format!(
                "wall clock {}",
                omnicode_tools::goal::format_goal_elapsed(goal.live_wall_clock_ms(now_ms))
            ));
        }
        let reason = format!(
            "Blocked after goal budget reached ({}{})",
            parts.join(", "),
            if outcome == "cancelled" {
                ", turn cancelled"
            } else {
                ""
            }
        );
        goal.set_status(
            GoalStatus::Blocked,
            Some(reason),
            now_ms,
            omnicode_tools::goal::GoalActor::Runtime,
        );
        return Some(goal.clone());
    }
    if outcome == "cancelled" {
        goal.set_status(
            GoalStatus::Paused,
            Some("Paused after interruption".to_string()),
            now_ms,
            omnicode_tools::goal::GoalActor::Runtime,
        );
        return Some(goal.clone());
    }
    Some(goal.clone())
}

/// Model-facing reminder for a goal at the start of a turn.
pub fn reminder_for(goal: &GoalState, now_ms: u64) -> Option<String> {
    match goal.status {
        GoalStatus::Active => Some(active_reminder(goal, now_ms)),
        GoalStatus::Paused => Some(paused_reminder(goal)),
        GoalStatus::Blocked => Some(blocked_reminder(goal)),
        GoalStatus::Complete => None,
    }
}

/// Durable event payload for a goal update.
pub fn event_payload(goal: Option<&GoalState>) -> serde_json::Value {
    omnicode_tools::goal::goal_event_payload_actor(goal, omnicode_tools::goal::GoalActor::Runtime)
}
