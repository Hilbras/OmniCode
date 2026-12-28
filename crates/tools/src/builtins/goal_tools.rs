//! Goal tools: `CreateGoal`, `GetGoal`, `UpdateGoal`, `SetGoalBudget`
//! (old `packages/Tools/src/features/goal/tools/*`). Main-agent only.
//!
//! The goal itself lives in `ctx.facts["goal"]`; each tool returns a
//! `ToolResult.note` JSON `{"kind":"goal_updated","goal":{...}|null}` which the
//! agent loop turns into a durable `goal_updated` event (and the SDK folds
//! back into the next turn's facts).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::builtins::goal_helpers::{budget_from_input, format_budget};
use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::goal::{GoalActor, GoalState, GoalStatus, MAX_GOAL_OBJECTIVE_LENGTH};
use crate::registry::Registry;

const MAIN_AGENT_ONLY: &str =
    "Goals are unavailable for subagents. Run goal lifecycle tools on the main agent.";

const CREATE_GOAL_DESCRIPTION: &str = "Create a durable, structured goal that the runtime will pursue across multiple turns.\n\nCall `CreateGoal` only when:\n\n- the user explicitly asks you to start a goal or work autonomously toward an outcome, or\n- a host goal-intake prompt asks you to create one.\n\nDo NOT create a goal for greetings, ordinary questions, or vague requests that lack a verifiable completion condition. A goal needs a checkable end state.\n\nInclude a `completionCriterion` when the user provides one, or when it can be stated without inventing new requirements. Keep `objective` concise; reference long task descriptions by file path rather than pasting them.\n\nCreating a goal fails if one already exists, so use `replace: true` only when the user explicitly wants to abandon the current goal and start a new one.";

const GET_GOAL_DESCRIPTION: &str = "Read the current goal: its objective, completion criterion, status, and budgets (turns, tokens, time, and how much of each remains). When the goal has stopped, it also reports the terminal reason.\n\nUse `GetGoal` before deciding whether to continue working, report completion, report a blocker, or respect a pause. It returns `{ \"goal\": null }` when there is no current goal.";

const UPDATE_GOAL_DESCRIPTION: &str = "Set the status of the current goal. This is how you resume, complete, or block an autonomous goal.\n\n- `active` — resume a paused or blocked goal when the user explicitly asks you to work on that goal.\n- `complete` — the objective is satisfied and any stated validation has passed. The goal ends and a completion summary is recorded. Before using this, verify the current state against the actual objective and every explicit requirement. Treat weak or indirect evidence as not complete. Do not use `complete` merely because a budget is nearly exhausted or you want to stop.\n- `blocked` — a genuine impasse prevents useful progress: an external condition, required user input, missing credentials or permissions, a persistent technical failure, or an impossible, unsafe, or contradictory objective. For non-terminal blockers, do not use `blocked` the first time you hit the blocker. The same blocking condition must repeat for at least 3 consecutive goal turns before you call `blocked`. If the objective itself is impossible, unsafe, or contradictory, call `blocked` in the same turn instead of running more goal turns.\n\nMost active goal turns should not call this tool. If you complete one useful slice of work and material work remains, end the turn normally without calling UpdateGoal; the runtime will prompt you to continue in the next goal turn.";

const SET_GOAL_BUDGET_DESCRIPTION: &str = "Set a hard budget limit for the current goal.\n\nUse this only when the user clearly gives a runtime limit, such as:\n\n- \"stop after 20 turns\"\n- \"use no more than 500k tokens\"\n- \"finish within 30 minutes\"\n\nDo not invent limits. Do not call this for vague wording such as \"spend some time\" or \"try to be quick\".\n\nSupported units: turns, tokens, milliseconds, seconds, minutes, hours.";

use crate::builtins::goal_helpers::{
    current_goal, goal_blocked_prompt, goal_completion_summary, model_goal_json, new_goal_id,
    note_for, now_ms,
};

pub struct CreateGoalTool {
    meta: ToolMeta,
}

impl Default for CreateGoalTool {
    fn default() -> Self {
        Self::new()
    }
}

impl CreateGoalTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "CreateGoal",
            CREATE_GOAL_DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "objective": {"type": "string", "description": "The objective to pursue. Must have a verifiable end state."},
                    "completionCriterion": {"type": "string", "description": "How to verify the goal is complete. Include when the user provides one."},
                    "replace": {"type": "boolean", "description": "Replace an existing active, paused, or blocked goal instead of failing."}
                },
                "required": ["objective"]
            }),
        );
        meta.aliases = vec!["create_goal".into(), "goal_create".into()];
        meta.side_effect = SideEffect::Session;
        meta.concurrent_safe = true;
        Self { meta }
    }
}

pub struct GetGoalTool {
    meta: ToolMeta,
}

impl Default for GetGoalTool {
    fn default() -> Self {
        Self::new()
    }
}

impl GetGoalTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "GetGoal",
            GET_GOAL_DESCRIPTION,
            json!({"type": "object", "additionalProperties": false, "properties": {}}),
        );
        meta.aliases = vec!["get_goal".into(), "goal_get".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        Self { meta }
    }
}

pub struct UpdateGoalTool {
    meta: ToolMeta,
}

impl Default for UpdateGoalTool {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdateGoalTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "UpdateGoal",
            UPDATE_GOAL_DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "status": {
                        "type": "string",
                        "enum": ["active", "complete", "blocked"],
                        "description": "The lifecycle status to set for the current goal."
                    }
                },
                "required": ["status"]
            }),
        );
        meta.aliases = vec!["update_goal".into(), "goal_update".into()];
        meta.side_effect = SideEffect::Session;
        meta.concurrent_safe = true;
        Self { meta }
    }
}

pub struct SetGoalBudgetTool {
    meta: ToolMeta,
}

impl Default for SetGoalBudgetTool {
    fn default() -> Self {
        Self::new()
    }
}

impl SetGoalBudgetTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "SetGoalBudget",
            SET_GOAL_BUDGET_DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "value": {"type": "number", "description": "The positive numeric budget value."},
                    "unit": {
                        "type": "string",
                        "enum": ["turns", "tokens", "milliseconds", "seconds", "minutes", "hours"],
                        "description": "The budget unit."
                    }
                },
                "required": ["value", "unit"]
            }),
        );
        meta.aliases = vec!["set_goal_budget".into(), "goal_budget".into()];
        meta.side_effect = SideEffect::Session;
        meta.concurrent_safe = true;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(CreateGoalTool::new()));
    registry.register(std::sync::Arc::new(GetGoalTool::new()));
    registry.register(std::sync::Arc::new(UpdateGoalTool::new()));
    registry.register(std::sync::Arc::new(SetGoalBudgetTool::new()));
}

#[async_trait]
impl Tool for CreateGoalTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn validate(&self, args: &Value) -> Vec<String> {
        let mut issues = crate::schema::validate_against(&self.meta.parameters, args);
        if let Some(objective) = args.get("objective").and_then(|v| v.as_str()) {
            if objective.trim().is_empty() {
                issues.push("field 'objective' must not be empty".into());
            } else if objective.chars().count() > MAX_GOAL_OBJECTIVE_LENGTH {
                issues.push(format!(
                    "field 'objective' is too long (max {MAX_GOAL_OBJECTIVE_LENGTH} characters)"
                ));
            }
        }
        issues
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        if !ctx.facts.contains_key("goal") {
            return ToolResult::err(MAIN_AGENT_ONLY);
        }
        let objective = args
            .get("objective")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if objective.is_empty() {
            return ToolResult::err("Goal objective is empty.");
        }
        if objective.chars().count() > MAX_GOAL_OBJECTIVE_LENGTH {
            return ToolResult::err(format!(
                "Goal objective is too long (max {MAX_GOAL_OBJECTIVE_LENGTH} characters). Put long content in a file and reference the file path."
            ));
        }
        let replace = args.get("replace").and_then(|v| v.as_bool()) == Some(true);
        let existing = current_goal(ctx);
        if let Some(goal) = &existing
            && goal.status.is_live()
            && !replace
        {
            return ToolResult::ok(
                "Goal not created: a goal already exists; use replace to start a new one.",
            );
        }
        let criterion = args
            .get("completionCriterion")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let state = GoalState::new(new_goal_id(), objective).with_criterion(criterion);
        let mut result = ToolResult::ok(model_goal_json(&state, now_ms()));
        result.note = note_for(Some(&state));
        result
    }
}

#[async_trait]
impl Tool for GetGoalTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, _args: Value, ctx: &ToolContext) -> ToolResult {
        if !ctx.facts.contains_key("goal") {
            return ToolResult::err(MAIN_AGENT_ONLY);
        }
        match current_goal(ctx) {
            Some(goal) => ToolResult::ok(model_goal_json(&goal, now_ms())),
            None => ToolResult::ok(json!({ "goal": Value::Null }).to_string()),
        }
    }
}

#[async_trait]
impl Tool for UpdateGoalTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        if !ctx.facts.contains_key("goal") {
            return ToolResult::err(MAIN_AGENT_ONLY);
        }
        let status_str = args.get("status").and_then(|v| v.as_str()).unwrap_or("");
        let Some(status) = GoalStatus::parse(status_str) else {
            return ToolResult::err("Invalid goal status. Use `active`, `complete`, or `blocked`.");
        };
        let now = now_ms();
        match (status, current_goal(ctx)) {
            (GoalStatus::Active, None) => ToolResult::ok("Goal not resumed: no current goal."),
            (GoalStatus::Active, Some(mut goal)) => {
                if goal.status == GoalStatus::Active {
                    return ToolResult::ok("Goal resumed.");
                }
                let was_paused_or_blocked =
                    matches!(goal.status, GoalStatus::Paused | GoalStatus::Blocked);
                if !was_paused_or_blocked {
                    return ToolResult::ok("Goal not resumed: no current goal.");
                }
                goal.set_status(GoalStatus::Active, None, now, GoalActor::Model);
                let mut result = ToolResult::ok("Goal resumed.");
                result.note = note_for(Some(&goal));
                result
            }
            (GoalStatus::Complete, None) => ToolResult::ok("Goal not completed: no active goal."),
            (GoalStatus::Complete, Some(mut goal)) => {
                if goal.status != GoalStatus::Active {
                    return ToolResult::ok("Goal not completed: no active goal.");
                }
                goal.set_status(GoalStatus::Complete, None, now, GoalActor::Model);
                let mut result = ToolResult::ok(goal_completion_summary(&goal));
                result.stop_turn = true;
                result.note = note_for(Some(&goal));
                result
            }
            (GoalStatus::Blocked, None) => ToolResult::ok("Goal not blocked: no active goal."),
            (GoalStatus::Blocked, Some(mut goal)) => {
                if goal.status != GoalStatus::Active {
                    return ToolResult::ok("Goal not blocked: no active goal.");
                }
                goal.set_status(GoalStatus::Blocked, None, now, GoalActor::Model);
                let mut result = ToolResult::ok(goal_blocked_prompt(&goal));
                result.stop_turn = true;
                result.note = note_for(Some(&goal));
                result
            }
            (GoalStatus::Paused, _) => {
                ToolResult::err("Invalid goal status. Use `active`, `complete`, or `blocked`.")
            }
        }
    }
}

#[async_trait]
impl Tool for SetGoalBudgetTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        if !ctx.facts.contains_key("goal") {
            return ToolResult::err(MAIN_AGENT_ONLY);
        }
        let Some(goal) = current_goal(ctx) else {
            return ToolResult::ok("Goal budget not set: no current goal.");
        };
        let value = args.get("value").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let unit = args.get("unit").and_then(|v| v.as_str()).unwrap_or("");
        let Some(budget) = budget_from_input(value, unit) else {
            return ToolResult::ok(format!(
                "Goal budget not set: {} is not a reasonable goal budget.",
                format_budget(value, unit)
            ));
        };
        let now = now_ms();
        let mut goal = goal;
        let over = goal.set_budget_limits(budget.clone(), now);
        let label = format_budget(value, unit);
        let mut result = if over {
            let mut r = ToolResult::ok(format!(
                "Goal budget set: {label}. The goal has already reached this budget and will stop now."
            ));
            r.stop_turn = true;
            r
        } else {
            ToolResult::ok(format!("Goal budget set: {label}."))
        };
        result.note = note_for(Some(&goal));
        result
    }
}
