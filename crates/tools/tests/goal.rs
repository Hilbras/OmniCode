//! Goal tools: CreateGoal / GetGoal / UpdateGoal / SetGoalBudget facts +
//! side-channel notes, and old budget/copy helpers.

use std::sync::Arc;

use omnicode_tools::builtins::goal_helpers::{budget_from_input, format_budget};
use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::goal::{GoalState, GoalStatus, active_reminder, paused_reminder};
use omnicode_tools::{Registry, Scheduler, builtins};
use serde_json::{Value, json};

fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

fn ctx_with_goal(goal: Value) -> ToolContext {
    let dir = tempfile::tempdir().unwrap();
    let mut ctx = ToolContext::new(dir.path());
    ctx.facts.insert("goal".into(), goal);
    ctx
}

fn call(name: &str, args: Value) -> CallRequest {
    CallRequest {
        call_id: "c1".into(),
        name: name.into(),
        args,
    }
}

#[tokio::test]
async fn create_get_update_cycle_returns_goal_notes() {
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ctx_with_goal(Value::Null);
    let created = sched
        .run_one(
            &r,
            &call(
                "CreateGoal",
                json!({"objective": "Ship feature X", "completionCriterion": "tests pass"}),
            ),
            &ctx,
        )
        .await;
    assert!(!created.is_error, "{}", created.content);
    let note: Value = serde_json::from_str(created.note.as_deref().unwrap()).unwrap();
    assert_eq!(note["kind"], "goal_updated");
    assert_eq!(note["actor"], "model");
    let goal = &note["goal"];
    assert_eq!(goal["objective"], "Ship feature X");
    assert_eq!(goal["status"], "active");
    assert_eq!(goal["completionCriterion"], "tests pass");
    // Output is model-facing JSON without goalId.
    let out: Value = serde_json::from_str(&created.content).unwrap();
    assert!(out["goal"].get("goalId").is_none());
    assert_eq!(out["goal"]["objective"], "Ship feature X");

    // Facts now carry the created goal (the agent loop persists it).
    let ctx = ctx_with_goal(note["goal"].clone());
    // A second create without replace is refused.
    let again = sched
        .run_one(&r, &call("CreateGoal", json!({"objective": "Other"})), &ctx)
        .await;
    assert!(
        again.content.contains("already exists"),
        "{}",
        again.content
    );
    // With replace it succeeds.
    let replaced = sched
        .run_one(
            &r,
            &call("CreateGoal", json!({"objective": "Other", "replace": true})),
            &ctx,
        )
        .await;
    let note: Value = serde_json::from_str(replaced.note.as_deref().unwrap()).unwrap();
    assert_eq!(note["goal"]["objective"], "Other");

    // GetGoal with no goal returns {goal: null}.
    let empty_ctx = ctx_with_goal(Value::Null);
    let empty = sched
        .run_one(&r, &call("GetGoal", json!({})), &empty_ctx)
        .await;
    assert_eq!(empty.content, "{\"goal\":null}");

    // UpdateGoal complete stops the turn and returns the summary prompt.
    let goal_state = GoalState::new("g1", "Ship").with_criterion(Some("tests pass".into()));
    let goal_val = serde_json::to_value(&goal_state).unwrap();
    let ctx2 = ctx_with_goal(goal_val);
    let complete = sched
        .run_one(
            &r,
            &call("UpdateGoal", json!({"status": "complete"})),
            &ctx2,
        )
        .await;
    assert!(complete.stop_turn);
    assert!(complete.content.contains("Goal completed successfully"));
    assert!(complete.content.contains("Do not call more goal tools"));
    let note: Value = serde_json::from_str(complete.note.as_deref().unwrap()).unwrap();
    assert_eq!(note["goal"]["status"], "complete");

    let blocked = sched
        .run_one(&r, &call("UpdateGoal", json!({"status": "blocked"})), &ctx2)
        .await;
    assert!(blocked.stop_turn);
    assert!(blocked.content.contains("Goal blocked."));
    let blocked_note: Value = serde_json::from_str(blocked.note.as_deref().unwrap()).unwrap();
    assert_eq!(blocked_note["goal"]["status"], "blocked");
    // Resuming a blocked goal via UpdateGoal active updates the state.
    let ctx3 = ctx_with_goal(blocked_note["goal"].clone());
    let resumed = sched
        .run_one(&r, &call("UpdateGoal", json!({"status": "active"})), &ctx3)
        .await;
    let note: Value = serde_json::from_str(resumed.note.as_deref().unwrap()).unwrap();
    assert_eq!(note["goal"]["status"], "active");
}

#[tokio::test]
async fn goal_tools_err_without_goal_fact_key_subagent() {
    let r = registry();
    let sched = Scheduler::new();
    let dir = tempfile::tempdir().unwrap();
    let ctx = ToolContext::new(dir.path());
    for (name, args) in [
        ("CreateGoal", json!({"objective": "x"})),
        ("GetGoal", json!({})),
        ("UpdateGoal", json!({"status": "complete"})),
        ("SetGoalBudget", json!({"value": 5, "unit": "turns"})),
    ] {
        let res = sched.run_one(&r, &call(name, args), &ctx).await;
        assert!(res.is_error, "{name} should fail");
        assert!(
            res.content.contains("unavailable for subagents"),
            "{}",
            res.content
        );
    }
}

#[tokio::test]
async fn set_goal_budget_merges_limits_and_reports_over_budget() {
    let r = registry();
    let sched = Scheduler::new();
    let dir = tempfile::tempdir().unwrap();
    let mut ctx = ToolContext::new(dir.path());
    let mut goal = GoalState::new("g1", "Ship");
    goal.turns_used = 3;
    ctx.facts
        .insert("goal".into(), serde_json::to_value(&goal).unwrap());
    let res = sched
        .run_one(
            &r,
            &call("SetGoalBudget", json!({"value": 20, "unit": "turns"})),
            &ctx,
        )
        .await;
    assert!(
        res.content.contains("Goal budget set: 20 turns."),
        "{}",
        res.content
    );
    let note: Value = serde_json::from_str(res.note.as_deref().unwrap()).unwrap();
    assert_eq!(note["goal"]["budgetLimits"]["turnBudget"], 20);
    assert!(!res.stop_turn);
    // Budget already reached (3 turns used, budget 2) stops the turn.
    let res = sched
        .run_one(
            &r,
            &call("SetGoalBudget", json!({"value": 2, "unit": "turns"})),
            &ctx,
        )
        .await;
    assert!(res.stop_turn);
    assert!(res.content.contains("already reached this budget"));
    // Unreasonable value rejected.
    let res = sched
        .run_one(
            &r,
            &call(
                "SetGoalBudget",
                json!({"value": 0.5, "unit": "milliseconds"}),
            ),
            &ctx,
        )
        .await;
    assert!(res.content.contains("not a reasonable goal budget"));
}

#[test]
fn budget_helpers_and_reminders() {
    assert_eq!(
        budget_from_input(20.0, "turns").unwrap().turn_budget,
        Some(20)
    );
    assert_eq!(
        budget_from_input(30.0, "minutes")
            .unwrap()
            .wall_clock_budget_ms,
        Some(1_800_000)
    );
    assert!(budget_from_input(0.0, "turns").is_none());
    assert_eq!(format_budget(20.0, "turns"), "20 turns");
    assert_eq!(format_budget(1.0, "turns"), "1 turn");
    let state = GoalState::new("g1", "Ship it").with_criterion(Some("tests pass".into()));
    let reminder = active_reminder(&state, 0);
    assert!(reminder.contains("<untrusted_objective>\nShip it\n</untrusted_objective>"));
    assert!(reminder.contains("Completion criterion: tests pass"));
    assert!(reminder.contains("Status: active"));
    let mut paused = state.clone();
    paused.set_status(
        GoalStatus::Paused,
        Some("Paused after interruption".into()),
        0,
        omnicode_tools::goal::GoalActor::User,
    );
    let paused_text = paused_reminder(&paused);
    assert!(paused_text.contains("currently paused (Paused after interruption)"));
}
