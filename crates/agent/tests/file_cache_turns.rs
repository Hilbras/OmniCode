//! FileReadCache across agent turns (spec 0021a): a read in one turn
//! authorizes an edit in a later turn through the shared session cache.

#[allow(dead_code)]
mod common;

use std::sync::Arc;

use common::{Scripted, done_event};
use omnicode_agent::{AgentConfig, TurnOutcome, run_turn};
use omnicode_providers::StreamEvent;
use omnicode_tools::builtins;
use serde_json::json;

fn tool_step(id: &str, name: &str, args: serde_json::Value) -> Vec<StreamEvent> {
    vec![
        StreamEvent::ToolCall {
            id: id.into(),
            name: name.into(),
            args,
        },
        done_event(),
    ]
}

fn text_step(text: &str) -> Vec<StreamEvent> {
    vec![StreamEvent::TextDelta { text: text.into() }, done_event()]
}

#[tokio::test]
async fn read_in_one_turn_authorizes_edit_in_next_turn() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.txt");
    std::fs::write(&file, "hello\n").unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.guards.repeat_breaker = false;
    let registry = Arc::new(builtins::registry());

    // Turn 1 reads the file into the session's shared FileReadCache.
    let hooks = Scripted::new(vec![
        tool_step("r1", "Read", json!({"path": "note.txt"})),
        text_step("read"),
    ]);
    let mut history = vec![omnicode_providers::Message::user("read it")];
    let mut emits = Vec::new();
    let first = run_turn(&cfg, registry.clone(), &hooks, &mut history, &mut emits).await;
    assert_eq!(first.outcome, TurnOutcome::Completed);

    // Turn 2 (same AgentConfig/session cache) edits without a new Read.
    let hooks = Scripted::new(vec![
        tool_step(
            "e1",
            "Edit",
            json!({"path": "note.txt", "old_string": "hello", "new_string": "world"}),
        ),
        text_step("edited"),
    ]);
    let mut history = vec![omnicode_providers::Message::user("edit it")];
    let mut emits = Vec::new();
    let second = run_turn(&cfg, registry.clone(), &hooks, &mut history, &mut emits).await;
    assert_eq!(second.outcome, TurnOutcome::Completed);
    let result = second
        .events
        .iter()
        .find(|e| e.kind == "tool_result")
        .unwrap();
    assert_eq!(result.payload["is_error"], false, "{}", result.payload);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "world\n");

    // External change after the edit invalidates the snapshot: next turn's
    // edit is rejected as stale until the file is read again.
    std::thread::sleep(std::time::Duration::from_millis(5));
    std::fs::write(&file, "external\n").unwrap();
    let hooks = Scripted::new(vec![
        tool_step(
            "e2",
            "Edit",
            json!({"path": "note.txt", "old_string": "external", "new_string": "x"}),
        ),
        text_step("blocked"),
    ]);
    let mut history = vec![omnicode_providers::Message::user("edit again")];
    let mut emits = Vec::new();
    let third = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    let stale = third
        .events
        .iter()
        .find(|e| e.kind == "tool_result")
        .unwrap();
    assert_eq!(stale.payload["is_error"], true);
    assert!(
        stale.payload["output"]
            .as_str()
            .unwrap()
            .contains("FILE_CHANGED_SINCE_READ"),
        "{}",
        stale.payload["output"]
    );
}
