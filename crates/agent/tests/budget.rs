//! Agent turn hard-budget tests (spec 0023e).

#[allow(dead_code)]
mod common;

use std::sync::Arc;

use common::{Scripted, done_event};
use omnicode_agent::{AgentConfig, BudgetLimit, TurnBudget, TurnOutcome, run_turn};
use omnicode_providers::{StopReason, StreamEvent, Usage};
use omnicode_tools::builtins;
use serde_json::json;

fn config(dir: &std::path::Path) -> AgentConfig {
    let mut cfg = AgentConfig::new(dir, "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.max_steps = 4;
    cfg
}

#[tokio::test]
async fn token_budget_stops_after_response_before_tool_calls() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = config(dir.path());
    cfg.budget = Some(TurnBudget {
        tokens: Some(BudgetLimit {
            scope: "agent".into(),
            limit_value: 50,
            base: 0,
        }),
        wall_clock_ms: None,
    });
    let hooks = Scripted::new(vec![vec![
        StreamEvent::ToolCall {
            id: "t1".into(),
            name: "GetContextRemaining".into(),
            args: json!({}),
        },
        StreamEvent::Usage(Usage {
            input_tokens: 30,
            output_tokens: 20,
            ..Default::default()
        }),
        done_event(),
    ]]);
    let registry = Arc::new(builtins::registry());
    let mut history = vec![omnicode_providers::Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::BudgetReached);
    let hit = result
        .events
        .iter()
        .find(|e| e.kind == "budget_reached")
        .expect("budget_reached event");
    assert_eq!(hit.payload["scope"], "agent");
    assert_eq!(hit.payload["limit"], "tokens");
    assert_eq!(hit.payload["used"], 50);
    assert_eq!(hit.payload["limit_value"], 50);
    // The assistant response is recorded, but the tool batch never runs.
    assert!(
        result.events.iter().any(|e| e.kind == "assistant_message"),
        "assistant message recorded before stop"
    );
    assert!(
        !result.events.iter().any(|e| e.kind == "tool_result"),
        "tool calls must not execute after budget stop"
    );
    assert_eq!(hooks.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[tokio::test]
async fn token_budget_below_limit_completes() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = config(dir.path());
    cfg.budget = Some(TurnBudget {
        tokens: Some(BudgetLimit {
            scope: "session".into(),
            limit_value: 51,
            base: 0,
        }),
        wall_clock_ms: None,
    });
    let hooks = Scripted::new(vec![vec![
        StreamEvent::TextDelta {
            text: "done".into(),
        },
        StreamEvent::Usage(Usage {
            input_tokens: 30,
            output_tokens: 20,
            ..Default::default()
        }),
        StreamEvent::Done {
            stop: StopReason::EndTurn,
        },
    ]]);
    let registry = Arc::new(builtins::registry());
    let mut history = vec![omnicode_providers::Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert!(
        !result.events.iter().any(|e| e.kind == "budget_reached"),
        "just below the limit must not trigger"
    );
}

#[tokio::test]
async fn wall_clock_budget_stops_before_first_model_call() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = config(dir.path());
    cfg.budget = Some(TurnBudget {
        tokens: None,
        wall_clock_ms: Some(BudgetLimit {
            scope: "session".into(),
            limit_value: 1_000,
            base: 1_000,
        }),
    });
    let hooks = Scripted::new(vec![vec![
        StreamEvent::TextDelta {
            text: "never".into(),
        },
        done_event(),
    ]]);
    let registry = Arc::new(builtins::registry());
    let mut history = vec![omnicode_providers::Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::BudgetReached);
    let hit = result
        .events
        .iter()
        .find(|e| e.kind == "budget_reached")
        .expect("budget_reached event");
    assert_eq!(hit.payload["scope"], "session");
    assert_eq!(hit.payload["limit"], "wall_clock");
    assert_eq!(hit.payload["limit_value"], 1_000);
    assert_eq!(hooks.calls.load(std::sync::atomic::Ordering::SeqCst), 0);
}
