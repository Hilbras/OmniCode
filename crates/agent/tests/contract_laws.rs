//! Agent contract-law tests (spec 0021d): per-call rejection keeps siblings
//! running, and cancellation during a tool is not a tool result.

#[allow(dead_code)]
mod common;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use common::{Scripted, done_event};
use omnicode_agent::{AgentConfig, TurnOutcome, run_turn};
use omnicode_providers::StreamEvent;
use omnicode_tools::contract::{Tool, ToolContext, ToolMeta, ToolResult};
use omnicode_tools::{Registry, builtins};
use serde_json::{Value, json};

fn tool_call(id: &str, name: &str, args: Value) -> StreamEvent {
    StreamEvent::ToolCall {
        id: id.into(),
        name: name.into(),
        args,
    }
}

#[tokio::test]
async fn unknown_call_fails_only_that_call() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.txt");
    std::fs::write(&file, "hello").unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let hooks = Scripted::new(vec![
        vec![
            tool_call("u1", "DoesNotExist", json!({})),
            tool_call("r1", "Read", json!({"path": file.to_string_lossy()})),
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
    assert_eq!(results.len(), 2, "{:?}", result.events);
    let unknown = results
        .iter()
        .find(|e| e.payload["call_id"] == "u1")
        .unwrap();
    assert_eq!(unknown.payload["is_error"], true);
    assert!(
        unknown.payload["output"]
            .as_str()
            .unwrap()
            .contains("unknown tool"),
        "{}",
        unknown.payload
    );
    let read = results
        .iter()
        .find(|e| e.payload["call_id"] == "r1")
        .unwrap();
    assert_eq!(read.payload["is_error"], false, "{}", read.payload);
    assert!(read.payload["output"].as_str().unwrap().contains("hello"));
}

#[tokio::test]
async fn hook_removed_call_is_rejected_individually_and_siblings_run() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.txt");
    std::fs::write(&file, "hello").unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    // Only Read is advertised/allowed; a scripted Write call is rejected alone.
    cfg.allowed_tools = Some(vec!["Read".into()]);
    let hooks = Scripted::new(vec![
        vec![
            tool_call("w1", "Write", json!({"path": "x.txt", "content": "nope"})),
            tool_call("r1", "Read", json!({"path": file.to_string_lossy()})),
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
    assert_eq!(results.len(), 2, "{:?}", result.events);
    let rejected = results
        .iter()
        .find(|e| e.payload["call_id"] == "w1")
        .unwrap();
    assert_eq!(rejected.payload["is_error"], true);
    assert!(
        !dir.path().join("x.txt").exists(),
        "rejected call must not run"
    );
    let read = results
        .iter()
        .find(|e| e.payload["call_id"] == "r1")
        .unwrap();
    assert_eq!(read.payload["is_error"], false);
}

struct SlowTool {
    meta: ToolMeta,
}

#[async_trait]
impl Tool for SlowTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }
    async fn execute(&self, _args: Value, _ctx: &ToolContext) -> ToolResult {
        tokio::time::sleep(Duration::from_millis(500)).await;
        ToolResult::ok("late")
    }
}

#[tokio::test]
async fn cancellation_during_tool_is_not_a_tool_result() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let cancel = cfg.cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(60)).await;
        cancel.cancel();
    });
    let hooks = Scripted::new(vec![vec![tool_call("s1", "Slow", json!({})), done_event()]]);
    let mut registry = Registry::new();
    let mut meta = ToolMeta::new("Slow", "slow", json!({"type": "object"}));
    meta.side_effect = omnicode_tools::SideEffect::Session;
    registry.register(Arc::new(SlowTool { meta }));
    let registry = Arc::new(registry);
    let mut history = vec![omnicode_providers::Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Cancelled);
    assert!(
        result.events.iter().all(|e| e.kind != "tool_result"),
        "cancellation must not be recorded as a tool result: {:?}",
        result.events
    );
}
