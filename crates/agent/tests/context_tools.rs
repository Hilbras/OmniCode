//! Agent wiring for context tools (spec 0021f).

#[allow(dead_code)]
mod common;

use std::sync::Arc;

use common::{Scripted, done_event};
use omnicode_agent::{AgentConfig, TurnOutcome, run_turn};
use omnicode_providers::StreamEvent;
use omnicode_tools::builtins;
use serde_json::json;

fn tool_call(id: &str, name: &str, args: serde_json::Value) -> StreamEvent {
    StreamEvent::ToolCall {
        id: id.into(),
        name: name.into(),
        args,
    }
}

#[tokio::test]
async fn context_tools_read_facts_and_emit_fresh_window_event() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.context_facts = json!({
        "window": 1000,
        "used": 400,
        "measured": 300,
        "estimated": 400,
        "system": 50,
        "messages": 300,
        "tools": 50,
        "measured_input": 250,
        "measured_output": 50
    });
    let hooks = Scripted::new(vec![
        vec![
            tool_call("g1", "GetContextRemaining", json!({})),
            tool_call(
                "n1",
                "NewContextWindow",
                json!({"instruction": "keep the task plan"}),
            ),
            done_event(),
        ],
        vec![
            StreamEvent::TextDelta {
                text: "done".into(),
            },
            done_event(),
        ],
    ]);
    let registry = Arc::new(builtins::registry());
    let mut history = vec![omnicode_providers::Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    let results: Vec<_> = result
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert_eq!(results.len(), 2);
    let report = results
        .iter()
        .find(|e| e.payload["call_id"] == "g1")
        .unwrap();
    let output = report.payload["output"].as_str().unwrap();
    assert!(output.contains("context_tokens: 400"), "{output}");
    assert!(output.contains("remaining_tokens: 600"), "{output}");
    let scheduled = results
        .iter()
        .find(|e| e.payload["call_id"] == "n1")
        .unwrap();
    assert_eq!(
        scheduled.payload["is_error"], false,
        "{}",
        scheduled.payload
    );
    let event = result
        .events
        .iter()
        .find(|e| e.kind == "new_context_window_requested")
        .expect("fresh context window event");
    assert_eq!(event.payload["instruction"], "keep the task plan");
}
