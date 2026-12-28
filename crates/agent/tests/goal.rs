//! Agent-loop goal tests: CreateGoal/UpdateGoal tool notes emit durable
//! `goal_updated` events; SetGoalBudget over-budget stops the turn.

use std::sync::{Arc, Mutex};

use omnicode_agent::{
    AgentConfig, AgentEvent, ApprovalOutcome, ApprovalPrompt, TurnHooks, TurnOutcome, run_turn,
};
use omnicode_providers::{ModelRequest, StreamEvent};
use omnicode_tools::builtins::registry;
use serde_json::{Value, json};

struct Scripted {
    steps: Mutex<Vec<Vec<StreamEvent>>>,
}

impl Scripted {
    fn new(steps: Vec<Vec<StreamEvent>>) -> Self {
        Self {
            steps: Mutex::new(steps),
        }
    }
}

impl TurnHooks for Scripted {
    fn model_call(
        &self,
        _request: ModelRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>,
    > {
        let next = {
            let mut steps = self.steps.lock().unwrap();
            if steps.is_empty() {
                None
            } else {
                Some(steps.remove(0))
            }
        };
        Box::pin(async move { next.ok_or_else(|| "no more scripted steps".to_string()) })
    }

    fn approve(
        &self,
        _prompt: ApprovalPrompt,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ApprovalOutcome> + Send + '_>> {
        Box::pin(async { ApprovalOutcome::Allow })
    }
}

fn done() -> StreamEvent {
    StreamEvent::Done {
        stop: omnicode_providers::StopReason::EndTurn,
    }
}

fn tool_step(id: &str, name: &str, args: Value) -> Vec<StreamEvent> {
    vec![
        StreamEvent::ToolCall {
            id: id.into(),
            name: name.into(),
            args,
        },
        done(),
    ]
}

fn text_step(text: &str) -> Vec<StreamEvent> {
    vec![StreamEvent::TextDelta { text: text.into() }, done()]
}

#[tokio::test]
async fn create_goal_emits_goal_updated_and_get_goal_reads_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let hooks = Scripted::new(vec![
        tool_step(
            "c1",
            "CreateGoal",
            json!({"objective": "Ship feature X", "completionCriterion": "tests pass"}),
        ),
        tool_step("c2", "GetGoal", json!({})),
        text_step("Goal created."),
    ]);
    let mut history = vec![omnicode_providers::Message::user("start a goal")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    let updates: Vec<&AgentEvent> = result
        .events
        .iter()
        .filter(|e| e.kind == "goal_updated")
        .collect();
    assert_eq!(updates.len(), 1, "{:?}", result.events);
    assert_eq!(updates[0].payload["goal"]["objective"], "Ship feature X");
    assert_eq!(updates[0].payload["actor"], "model");
    let goal_results: Vec<&AgentEvent> = result
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert_eq!(goal_results.len(), 2);
    let get_out = goal_results[1].payload["output"].as_str().unwrap();
    assert!(
        get_out.contains("\"objective\":\"Ship feature X\""),
        "{get_out}"
    );
    assert!(!get_out.contains("goalId"), "{get_out}");
}

#[tokio::test]
async fn update_goal_complete_stops_turn_with_summary_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    cfg.goal = Some(omnicode_tools::goal::GoalState::new("g1", "Ship it"));
    let hooks = Scripted::new(vec![tool_step(
        "c1",
        "UpdateGoal",
        json!({"status": "complete"}),
    )]);
    let mut history = vec![omnicode_providers::Message::user("done?")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::StoppedByTool);
    let update = result
        .events
        .iter()
        .find(|e| e.kind == "goal_updated")
        .expect("goal_updated emitted");
    assert_eq!(update.payload["goal"]["status"], "complete");
    let tool_out = result
        .events
        .iter()
        .find(|e| e.kind == "tool_result")
        .unwrap()
        .payload["output"]
        .as_str()
        .unwrap();
    assert!(tool_out.contains("Goal completed successfully"));
}

#[tokio::test]
async fn set_goal_budget_over_budget_stops_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let mut goal = omnicode_tools::goal::GoalState::new("g1", "Ship it");
    goal.turns_used = 5;
    cfg.goal = Some(goal);
    let hooks = Scripted::new(vec![tool_step(
        "c1",
        "SetGoalBudget",
        json!({"value": 3, "unit": "turns"}),
    )]);
    let mut history = vec![omnicode_providers::Message::user("budget")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::StoppedByTool);
    let update = result
        .events
        .iter()
        .find(|e| e.kind == "goal_updated")
        .expect("goal_updated emitted");
    assert_eq!(update.payload["goal"]["budgetLimits"]["turnBudget"], 3);
}
