//! Tool result tests (spec 0018c): read-only turn dedupe, durable tool identity,
//! per-tool head+tail truncation with managed spill, native media untouched.

#[allow(dead_code)]
mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use common::{Scripted, done_event};
use omnicode_agent::{AgentConfig, TurnOutcome, run_turn};
use omnicode_providers::{Block, StreamEvent};
use omnicode_tools::contract::{Tool, ToolContext, ToolMeta, ToolResult};
use omnicode_tools::registry::Registry;
use serde_json::{Value, json};

struct CounterTool {
    meta: ToolMeta,
    counter: Arc<AtomicUsize>,
    output: String,
}

#[async_trait]
impl Tool for CounterTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }
    async fn execute(&self, _args: Value, _ctx: &ToolContext) -> ToolResult {
        self.counter.fetch_add(1, Ordering::SeqCst);
        ToolResult::ok(self.output.clone())
    }
}

fn tool(
    name: &str,
    read_only: bool,
    max: Option<usize>,
    counter: &Arc<AtomicUsize>,
    out: &str,
) -> Arc<CounterTool> {
    let mut meta = ToolMeta::new(name, name, json!({"type": "object"}));
    meta.read_only = read_only;
    if !read_only {
        meta.side_effect = omnicode_tools::contract::SideEffect::Workspace;
    }
    meta.max_output_bytes = max;
    Arc::new(CounterTool {
        meta,
        counter: counter.clone(),
        output: out.to_string(),
    })
}

fn call(id: &str, name: &str, args: Value) -> StreamEvent {
    StreamEvent::ToolCall {
        id: id.into(),
        name: name.into(),
        args,
    }
}

fn text_step(text: &str) -> Vec<StreamEvent> {
    vec![StreamEvent::TextDelta { text: text.into() }, done_event()]
}

#[tokio::test]
async fn dedupe_read_only_across_steps_never_mutating_and_event_identity() {
    let reads = Arc::new(AtomicUsize::new(0));
    let writes = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::new();
    registry.register(tool("CountRead", true, None, &reads, "read-result"));
    registry.register(tool("CountWrite", false, None, &writes, "write-result"));
    let step1 = vec![
        call("c1", "CountRead", json!({"key": "x"})),
        call("c2", "CountRead", json!({"key": "x"})),
        call("c3", "CountWrite", json!({"key": "x"})),
        call("c4", "CountWrite", json!({"key": "x"})),
        done_event(),
    ];
    let step2 = vec![call("c5", "CountRead", json!({"key": "x"})), done_event()];
    let hooks = Scripted::new(vec![step1, step2, text_step("done")]);
    let mut cfg = AgentConfig::new("/tmp", "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.guards.repeat_breaker = false;
    cfg.max_steps = 5;
    let mut history = vec![omnicode_providers::Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(result.steps, 3);
    assert_eq!(
        reads.load(Ordering::SeqCst),
        1,
        "read-only executes once per turn"
    );
    assert_eq!(
        writes.load(Ordering::SeqCst),
        2,
        "mutating calls never dedupe"
    );

    let results: Vec<_> = result
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert_eq!(results.len(), 5);
    let cached = |id: &str| {
        results
            .iter()
            .find(|e| e.payload["call_id"] == id)
            .unwrap()
            .payload["cached"]
            .as_bool()
            .unwrap()
    };
    assert!(!cached("c1"));
    assert!(cached("c2"), "same-batch duplicate is cached");
    assert!(!cached("c3"));
    assert!(!cached("c4"));
    assert!(cached("c5"), "cross-step duplicate is cached");

    // Durable tool identity: events carry assistant_message_id + call_id and
    // the tool_call event precedes its tool_results.
    let assistants: Vec<_> = result
        .events
        .iter()
        .filter(|e| e.kind == "assistant_message")
        .collect();
    assert_eq!(assistants.len(), 3);
    let first_id = assistants[0].payload["id"].as_str().unwrap().to_string();
    let second_id = assistants[1].payload["id"].as_str().unwrap().to_string();
    assert_ne!(first_id, second_id);
    let tool_call_pos = |pred: &dyn Fn(&Value) -> bool| {
        result.events.iter().position(|e| {
            e.kind == "tool_call"
                && e.payload["calls"]
                    .as_array()
                    .is_some_and(|calls| calls.iter().any(|c| pred(&c["id"])))
        })
    };
    let first_call_pos = tool_call_pos(&|id| id == "c1").unwrap();
    let second_call_pos = tool_call_pos(&|id| id == "c5").unwrap();
    let c1_pos = result
        .events
        .iter()
        .position(|e| e.kind == "tool_result" && e.payload["call_id"] == "c1")
        .unwrap();
    assert!(first_call_pos < c1_pos, "tool_call durable before result");
    assert_eq!(
        result.events[first_call_pos].payload["assistant_message_id"],
        first_id
    );
    assert_eq!(
        result.events[second_call_pos].payload["assistant_message_id"],
        second_id
    );
    for event in &results {
        assert!(event.payload["assistant_message_id"].is_string());
        assert!(event.payload["call_id"].is_string());
    }
    let c5 = results
        .iter()
        .find(|e| e.payload["call_id"] == "c5")
        .unwrap();
    assert_eq!(c5.payload["assistant_message_id"], second_id);
    // Cached result reaches the tool-role history block too.
    let tool_blocks: Vec<&Block> = history
        .iter()
        .filter(|m| m.role == omnicode_providers::Role::Tool)
        .flat_map(|m| m.blocks.iter())
        .collect();
    assert_eq!(tool_blocks.len(), 5);
}

#[tokio::test]
async fn truncation_spills_head_and_tail_to_managed_path_and_fails_loudly() {
    let big = format!("HEAD-{}TAIL", "x".repeat(2000));
    let media = format!("data:image/png;base64,{}", "A".repeat(500));
    let count = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::new();
    registry.register(tool("BigTool", true, Some(300), &count, &big));
    registry.register(tool("MediaTool", true, Some(20), &count, &media));
    let spill_dir = tempfile::tempdir().unwrap();
    let hooks = Scripted::new(vec![
        vec![
            call("c1", "BigTool", json!({})),
            call("c2", "MediaTool", json!({})),
            done_event(),
        ],
        text_step("done"),
    ]);
    let mut cfg = AgentConfig::new("/tmp", "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.guards.repeat_breaker = false;
    cfg.spill_dir = Some(spill_dir.path().to_path_buf());
    let mut history = vec![omnicode_providers::Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    let results: Vec<_> = result
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    let big_result = results
        .iter()
        .find(|e| e.payload["call_id"] == "c1")
        .unwrap();
    assert_eq!(big_result.payload["truncated"], true);
    let output = big_result.payload["output"].as_str().unwrap();
    assert!(
        output.chars().count() <= 300,
        "output len {}",
        output.chars().count()
    );
    assert!(output.starts_with("HEAD-"));
    assert!(output.ends_with("TAIL"));
    assert!(output.contains("output truncated"), "{output}");
    let path = big_result.payload["output_path"].as_str().unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), big);

    // Native media passes through untouched.
    let media_result = results
        .iter()
        .find(|e| e.payload["call_id"] == "c2")
        .unwrap();
    assert_eq!(media_result.payload["truncated"], false);
    assert_eq!(media_result.payload["output"], media);
    assert!(media_result.payload["output_path"].is_null());

    // Spill failure is an operational error result, not silent truncation.
    let blocker = tempfile::tempdir().unwrap();
    let blocker_file = blocker.path().join("not-a-dir");
    std::fs::write(&blocker_file, "x").unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::new();
    registry.register(tool("BigTool", true, Some(300), &count, &big));
    let hooks = Scripted::new(vec![
        vec![call("c1", "BigTool", json!({})), done_event()],
        text_step("done"),
    ]);
    let mut cfg = AgentConfig::new("/tmp", "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.spill_dir = Some(blocker_file);
    let mut history = vec![omnicode_providers::Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry), &hooks, &mut history, &mut emits).await;
    let failed = result
        .events
        .iter()
        .find(|e| e.kind == "tool_result")
        .unwrap();
    assert_eq!(failed.payload["is_error"], true);
    assert_eq!(failed.payload["truncated"], true);
    assert!(
        failed.payload["output"]
            .as_str()
            .unwrap()
            .contains("failed to retain truncated output"),
        "{}",
        failed.payload
    );
}
