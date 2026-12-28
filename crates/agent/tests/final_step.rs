//! Final-step tool choice: tools stay advertised with `tool_choice: none`.

#[allow(dead_code)]
mod common;

use std::sync::Arc;

use common::{Scripted, done_event, events_of};
use omnicode_agent::{AgentConfig, TurnOutcome, run_turn};
use omnicode_providers::{StreamEvent, ToolChoice};
use omnicode_tools::builtins::registry;

#[tokio::test]
async fn final_step_advertises_tools_with_tool_choice_none() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.txt");
    std::fs::write(&file, "hello").unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    cfg.max_steps = 2;
    let hooks = Scripted::new(vec![
        vec![
            StreamEvent::ToolCall {
                id: "call_1".into(),
                name: "Read".into(),
                args: serde_json::json!({"path": file.to_string_lossy()}),
            },
            done_event(),
        ],
        vec![
            StreamEvent::TextDelta {
                text: "done".into(),
            },
            done_event(),
        ],
    ]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("read it")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(result.steps, 2);
    let reqs = hooks.requests.lock().unwrap();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].tool_choice, None);
    assert_eq!(reqs[1].tool_choice, Some(ToolChoice::None));
    // The cached tool prefix is kept: identical, non-empty, name-sorted.
    assert!(!reqs[1].tools.is_empty());
    let first: Vec<&str> = reqs[0].tools.iter().map(|t| t.name.as_str()).collect();
    let second: Vec<&str> = reqs[1].tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(first, second);
    let mut sorted = second.clone();
    sorted.sort_unstable();
    assert_eq!(second, sorted);
}

#[tokio::test]
async fn final_step_never_executes_tools_when_provider_ignores_tool_choice() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.txt");
    std::fs::write(&file, "hello").unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.max_steps = 2;
    let tool_step = || {
        vec![
            StreamEvent::ToolCall {
                id: "call_loop".into(),
                name: "Read".into(),
                args: serde_json::json!({"path": file.to_string_lossy()}),
            },
            done_event(),
        ]
    };
    let hooks = Scripted::new(vec![tool_step(), tool_step()]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("loop")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::MaxSteps);
    assert_eq!(result.steps, 2);
    // Only the first step's batch executed; the final step's call is discarded.
    assert_eq!(events_of(&result, "tool_call").len(), 1);
    assert_eq!(events_of(&result, "tool_result").len(), 1);
    let reqs = hooks.requests.lock().unwrap();
    assert_eq!(reqs.last().unwrap().tool_choice, Some(ToolChoice::None));
}
