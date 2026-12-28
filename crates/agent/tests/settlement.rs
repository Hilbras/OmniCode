//! Settlement matrix (spec 0018c): exactly one settlement note per turn.

#[allow(dead_code)]
mod common;

use std::sync::Arc;

use async_trait::async_trait;
use common::{Scripted, done_event};
use omnicode_agent::{AgentConfig, TurnOutcome, run_turn};
use omnicode_providers::{StopReason, StreamEvent};
use omnicode_tools::builtins;
use omnicode_tools::contract::{Tool, ToolContext, ToolMeta, ToolResult};
use omnicode_tools::registry::Registry;
use serde_json::{Value, json};

struct StopTool {
    meta: ToolMeta,
}

#[async_trait]
impl Tool for StopTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }
    async fn execute(&self, _args: Value, _ctx: &ToolContext) -> ToolResult {
        let mut result = ToolResult::ok("stopped");
        result.stop_turn = true;
        result
    }
}

fn stop_registry() -> Arc<Registry> {
    let mut meta = ToolMeta::new("StopNow", "stop the turn", json!({"type": "object"}));
    meta.stop_turn_on_success = true;
    let mut registry = Registry::new();
    registry.register(Arc::new(StopTool { meta }));
    Arc::new(registry)
}

fn settlement_note_count(emits: &[omnicode_agent::AgentEvent]) -> usize {
    emits
        .iter()
        .filter(|e| e.kind == "note" && e.payload.get("turn_outcome").is_some())
        .count()
}

fn settlement_outcome(emits: &[omnicode_agent::AgentEvent]) -> String {
    emits
        .iter()
        .find(|e| e.kind == "note" && e.payload.get("turn_outcome").is_some())
        .unwrap()
        .payload["turn_outcome"]
        .as_str()
        .unwrap()
        .to_string()
}

fn base_config() -> AgentConfig {
    let mut cfg = AgentConfig::new("/tmp", "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.max_steps = 4;
    cfg
}

async fn assert_single(outcome: TurnOutcome, emits: &[omnicode_agent::AgentEvent]) {
    assert_eq!(
        settlement_note_count(emits),
        1,
        "exactly one settlement note"
    );
    assert_eq!(settlement_outcome(emits), outcome.as_str());
}

#[tokio::test]
async fn exactly_one_settlement_for_completed_failed_cancel_max_steps() {
    // Completed.
    let hooks = Scripted::new(vec![vec![
        StreamEvent::TextDelta { text: "ok".into() },
        done_event(),
    ]]);
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let result = run_turn(
        &base_config(),
        Arc::new(builtins::registry()),
        &hooks,
        &mut history,
        &mut emits,
    )
    .await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_single(TurnOutcome::Completed, &emits).await;

    // Failed (terminal model error).
    let hooks = Scripted::new(vec![]);
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let result = run_turn(
        &base_config(),
        Arc::new(builtins::registry()),
        &hooks,
        &mut history,
        &mut emits,
    )
    .await;
    assert_eq!(result.outcome, TurnOutcome::Failed);
    assert_single(TurnOutcome::Failed, &emits).await;

    // Cancelled before the first step.
    let cfg = base_config();
    cfg.cancel.cancel();
    let hooks = Scripted::new(vec![]);
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let result = run_turn(
        &cfg,
        Arc::new(builtins::registry()),
        &hooks,
        &mut history,
        &mut emits,
    )
    .await;
    assert_eq!(result.outcome, TurnOutcome::Cancelled);
    assert_single(TurnOutcome::Cancelled, &emits).await;

    // MaxSteps: final step tool calls are refused past the budget.
    let mut cfg = base_config();
    cfg.max_steps = 1;
    let hooks = Scripted::new(vec![vec![
        StreamEvent::ToolCall {
            id: "c1".into(),
            name: "Read".into(),
            args: json!({"path": "/definitely/missing"}),
        },
        done_event(),
    ]]);
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let result = run_turn(
        &cfg,
        Arc::new(builtins::registry()),
        &hooks,
        &mut history,
        &mut emits,
    )
    .await;
    assert_eq!(result.outcome, TurnOutcome::MaxSteps);
    assert_single(TurnOutcome::MaxSteps, &emits).await;

    // MaxTokens.
    let hooks = Scripted::new(vec![vec![
        StreamEvent::TextDelta { text: "cut".into() },
        StreamEvent::Done {
            stop: StopReason::MaxTokens,
        },
    ]]);
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let result = run_turn(
        &base_config(),
        Arc::new(builtins::registry()),
        &hooks,
        &mut history,
        &mut emits,
    )
    .await;
    assert_eq!(result.outcome, TurnOutcome::MaxTokens);
    assert_single(TurnOutcome::MaxTokens, &emits).await;
}

#[tokio::test]
async fn exactly_one_settlement_for_guard_stopped_and_stopped_by_tool() {
    // GuardStopped: hard cap of 1 on a repeated fingerprint.
    let mut cfg = base_config();
    cfg.guards.repeat_hard_cap = 1;
    let hooks = Scripted::new(vec![vec![
        StreamEvent::ToolCall {
            id: "c1".into(),
            name: "Read".into(),
            args: json!({"path": "/definitely/missing"}),
        },
        done_event(),
    ]]);
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let result = run_turn(
        &cfg,
        Arc::new(builtins::registry()),
        &hooks,
        &mut history,
        &mut emits,
    )
    .await;
    assert_eq!(result.outcome, TurnOutcome::GuardStopped);
    assert_single(TurnOutcome::GuardStopped, &emits).await;

    // StoppedByTool.
    let hooks = Scripted::new(vec![vec![
        StreamEvent::ToolCall {
            id: "s1".into(),
            name: "StopNow".into(),
            args: json!({}),
        },
        done_event(),
    ]]);
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let result = run_turn(
        &base_config(),
        stop_registry(),
        &hooks,
        &mut history,
        &mut emits,
    )
    .await;
    assert_eq!(result.outcome, TurnOutcome::StoppedByTool);
    assert_single(TurnOutcome::StoppedByTool, &emits).await;
}
