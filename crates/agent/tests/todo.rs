//! Agent-loop todo tests: TodoList write emits durable `todo_updated`, later
//! queries in the same turn see the new list, and a seeded list is visible.

use std::sync::{Arc, Mutex};

use omnicode_agent::{
    AgentConfig, AgentEvent, ApprovalOutcome, ApprovalPrompt, TurnHooks, TurnOutcome, run_turn,
};
use omnicode_providers::{ModelRequest, StreamEvent};
use omnicode_tools::builtins::registry;
use omnicode_tools::builtins::todo::{TodoItem, TodoStatus};
use serde_json::{Value, json};

struct Scripted {
    steps: Mutex<Vec<Vec<StreamEvent>>>,
    requests: Mutex<Vec<ModelRequest>>,
}

impl Scripted {
    fn new(steps: Vec<Vec<StreamEvent>>) -> Self {
        Self {
            steps: Mutex::new(steps),
            requests: Mutex::new(Vec::new()),
        }
    }
}

impl TurnHooks for Scripted {
    fn model_call(
        &self,
        request: ModelRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>,
    > {
        self.requests.lock().unwrap().push(request);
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
async fn todo_write_emits_todo_updated_event_and_next_query_sees_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let hooks = Scripted::new(vec![
        tool_step(
            "c1",
            "TodoList",
            json!({"todos": [
                {"title": "Write code", "status": "in_progress"},
                {"title": "Add tests", "status": "pending"}
            ]}),
        ),
        tool_step("c2", "TodoList", json!({})),
        text_step("done"),
    ]);
    let reg = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("track it")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, reg, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    // Durable todo_updated event right after the write tool call.
    let updates: Vec<&AgentEvent> = result
        .events
        .iter()
        .filter(|e| e.kind == "todo_updated")
        .collect();
    assert_eq!(updates.len(), 1, "{:?}", result.events);
    assert_eq!(updates[0].payload["todos"][0]["title"], "Write code");
    assert_eq!(updates[0].payload["todos"][0]["status"], "in_progress");
    // Query result reflects the new list (facts updated within the turn).
    let results: Vec<&AgentEvent> = result
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert_eq!(results.len(), 2);
    let query_out = results[1].payload["output"].as_str().unwrap();
    assert!(
        query_out.contains("[in_progress] Write code"),
        "{query_out}"
    );
    assert!(query_out.contains("[pending] Add tests"), "{query_out}");
    // A query call alone must not emit another todo_updated.
    let hooks2 = Scripted::new(vec![
        tool_step("c3", "TodoList", json!({})),
        text_step("ok"),
    ]);
    let mut history2 = vec![omnicode_providers::Message::user("what")];
    let mut emits2 = Vec::new();
    let mut cfg2 = AgentConfig::new(dir.path(), "test-model");
    cfg2.permission_mode = "auto".into();
    cfg2.todos = vec![TodoItem {
        title: "seeded".into(),
        status: TodoStatus::Pending,
    }];
    let result2 = run_turn(
        &cfg2,
        Arc::new(registry()),
        &hooks2,
        &mut history2,
        &mut emits2,
    )
    .await;
    assert!(!result2.events.iter().any(|e| e.kind == "todo_updated"));
    let out = result2
        .events
        .iter()
        .find(|e| e.kind == "tool_result")
        .unwrap()
        .payload["output"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(out.contains("[pending] seeded"), "{out}");
}

#[tokio::test]
async fn todo_clear_emits_empty_todo_updated() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    cfg.todos = vec![TodoItem {
        title: "old".into(),
        status: TodoStatus::Done,
    }];
    let hooks = Scripted::new(vec![
        tool_step("c1", "TodoList", json!({"todos": []})),
        text_step("cleared"),
    ]);
    let mut history = vec![omnicode_providers::Message::user("clear")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    let update = result
        .events
        .iter()
        .find(|e| e.kind == "todo_updated")
        .expect("todo_updated emitted");
    assert_eq!(update.payload["todos"], json!([]));
}
