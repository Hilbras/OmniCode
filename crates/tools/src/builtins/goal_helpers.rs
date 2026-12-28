//! Goal tool helpers: budget parsing/formatting and objective validation.

use crate::contract::ToolContext;
use crate::goal::{GoalBudgetLimits, GoalState, goal_to_value};
use serde_json::{Value, json};

/// Convert a `(value, unit)` pair into budget limits (old
/// `budgetLimitsFromInput`). Returns None when the value is not reasonable.
pub fn budget_from_input(value: f64, unit: &str) -> Option<GoalBudgetLimits> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    match unit {
        "turns" => Some(GoalBudgetLimits {
            turn_budget: Some((value.round() as u64).max(1)),
            ..Default::default()
        }),
        "tokens" => Some(GoalBudgetLimits {
            token_budget: Some((value.round() as u64).max(1)),
            ..Default::default()
        }),
        "milliseconds" => (value >= 1.0).then_some(GoalBudgetLimits {
            wall_clock_budget_ms: Some(value.round() as u64),
            ..Default::default()
        }),
        "seconds" => {
            let ms = value * 1000.0;
            (ms >= 1000.0 && ms.is_finite() && ms <= u64::MAX as f64).then_some(GoalBudgetLimits {
                wall_clock_budget_ms: Some(ms.round() as u64),
                ..Default::default()
            })
        }
        "minutes" => {
            let ms = value * 60_000.0;
            (ms >= 1000.0 && ms.is_finite() && ms <= u64::MAX as f64).then_some(GoalBudgetLimits {
                wall_clock_budget_ms: Some(ms.round() as u64),
                ..Default::default()
            })
        }
        "hours" => {
            let ms = value * 3_600_000.0;
            (ms >= 1000.0 && ms.is_finite() && ms <= u64::MAX as f64).then_some(GoalBudgetLimits {
                wall_clock_budget_ms: Some(ms.round() as u64),
                ..Default::default()
            })
        }
        _ => None,
    }
}

/// Human label for a budget (old `formatBudget`).
pub fn format_budget(value: f64, unit: &str) -> String {
    let normalized = match unit {
        "turns" | "tokens" => (value.round() as i64).max(1) as f64,
        _ => value,
    };
    let singular = unit.strip_suffix('s').unwrap_or(unit);
    let label = if normalized == 1.0 { singular } else { unit };
    let shown = if normalized.fract() == 0.0 {
        format!("{}", normalized as i64)
    } else {
        format!("{normalized}")
    };
    format!("{shown} {label}")
}

/// Fact read helper: the current goal from `ctx.facts["goal"]`.
pub fn current_goal(ctx: &ToolContext) -> Option<GoalState> {
    ctx.facts.get("goal").and_then(crate::goal::goal_from_value)
}

pub fn note_for(goal: Option<&GoalState>) -> Option<String> {
    Some(
        json!({
            "kind": "goal_updated",
            "actor": "model",
            "goal": goal.map(goal_to_value).unwrap_or(Value::Null),
        })
        .to_string(),
    )
}

/// Old `goalResultForModel`: serialize `{goal}` without the internal id.
pub fn model_goal_json(goal: &GoalState, now_ms: u64) -> String {
    let mut snap = goal.snapshot(now_ms);
    snap.goal_id.clear();
    let mut value = serde_json::to_value(&snap).unwrap_or(Value::Null);
    if let Some(obj) = value.as_object_mut() {
        obj.remove("goalId");
    }
    json!({ "goal": value }).to_string()
}

/// Old `formatGoalCompletionSummaryPrompt`.
pub fn goal_completion_summary(goal: &GoalState) -> String {
    let head = match &goal.terminal_reason {
        Some(reason) => format!("Goal completed successfully: {reason}."),
        None => "Goal completed successfully.".to_string(),
    };
    let turns = format!(
        "{} turn{}",
        goal.turns_used,
        if goal.turns_used == 1 { "" } else { "s" }
    );
    let stats = format!(
        "Worked {turns} over {}, using {} tokens.",
        crate::goal::format_goal_elapsed(goal.wall_clock_ms),
        goal.tokens_used
    );
    format!(
        "{head}\n{stats}\n\nWrite a concise final message for the user. State that the goal is complete, summarize the main work completed, and mention any validation you ran. Do not call more goal tools."
    )
}

/// Old `buildGoalBlockedReasonPrompt`.
pub fn goal_blocked_prompt(goal: &GoalState) -> String {
    let turns = format!(
        "{} turn{}",
        goal.turns_used,
        if goal.turns_used == 1 { "" } else { "s" }
    );
    let stats = format!(
        "Worked {turns} over {}, using {} tokens.",
        crate::goal::format_goal_elapsed(goal.wall_clock_ms),
        goal.tokens_used
    );
    format!(
        "Goal blocked.\n{stats}\n\nWrite a concise final message for the user. State that the goal is blocked, explain the concrete blocker, and say what input or change is needed before work can continue. Do not call more goal tools."
    )
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn new_goal_id() -> String {
    let ms = now_ms();
    format!("goal-{ms:x}")
}
