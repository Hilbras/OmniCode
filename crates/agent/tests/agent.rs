//! Agent loop tests with scripted model hooks.

mod common;

use std::sync::Arc;

use common::{Scripted, done_event, events_of, usage_event};
use omnicode_agent::{AgentConfig, ApprovalOutcome, TurnOutcome, run_turn};
use omnicode_providers::StreamEvent;
use omnicode_tools::builtins::registry;

#[tokio::test]
async fn text_only_turn_completes_and_emits_events() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let hooks = Scripted::new(vec![vec![
        StreamEvent::TextDelta {
            text: "Hello ".into(),
        },
        StreamEvent::TextDelta {
            text: "world".into(),
        },
        usage_event(),
        done_event(),
    ]]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(result.steps, 1);
    assert_eq!(result.usage.input_tokens, 10);
    assert_eq!(result.usage.output_tokens, 5);
    let msg = events_of(&result, "assistant_message");
    assert_eq!(msg.len(), 1);
    assert_eq!(msg[0].payload["text"], "Hello world");
    assert!(!events_of(&result, "assistant_delta").is_empty());
    assert_eq!(history.len(), 2);
    // History carries the tool specs so the model can call tools.
    let reqs = hooks.requests.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    assert!(!reqs[0].tools.is_empty());
    assert!(reqs[0].tools.iter().any(|t| t.name == "Read"));
}

#[tokio::test]
async fn tool_call_runs_read_then_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.txt");
    std::fs::write(&file, "hello from disk").unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let hooks = Scripted::new(vec![
        vec![
            StreamEvent::ToolCall {
                id: "call_1".into(),
                name: "Read".into(),
                args: serde_json::json!({"path": file.to_string_lossy()}),
            },
            usage_event(),
            done_event(),
        ],
        vec![
            StreamEvent::TextDelta {
                text: "The file says hello.".into(),
            },
            usage_event(),
            done_event(),
        ],
    ]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("read note.txt")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(result.steps, 2);
    assert_eq!(result.usage.input_tokens, 20);
    let calls = events_of(&result, "tool_call");
    assert_eq!(calls.len(), 1);
    let results = events_of(&result, "tool_result");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].payload["name"], "Read");
    assert!(
        results[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("hello from disk")
    );
    assert_eq!(results[0].payload["is_error"], false);
    // The second model request includes the assistant tool call + tool result.
    let reqs = hooks.requests.lock().unwrap();
    assert_eq!(reqs.len(), 2);
    let second = &reqs[1].messages;
    assert!(second.iter().any(|m| {
        m.blocks
            .iter()
            .any(|b| matches!(b, omnicode_providers::Block::ToolResult { .. }))
    }));
}

#[tokio::test]
async fn risky_tool_asks_and_denied_call_feeds_error_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let hooks = Scripted::with_approvals(
        vec![
            vec![
                StreamEvent::ToolCall {
                    id: "call_bash".into(),
                    name: "Bash".into(),
                    args: serde_json::json!({"command": "echo should-not-run"}),
                },
                done_event(),
            ],
            vec![
                StreamEvent::TextDelta {
                    text: "Understood, I won't run it.".into(),
                },
                done_event(),
            ],
        ],
        vec![ApprovalOutcome::Deny],
    );
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("run a command")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(events_of(&result, "approval_requested").len(), 1);
    let decided = events_of(&result, "approval_decided");
    assert_eq!(decided.len(), 1);
    assert_eq!(decided[0].payload["decision"], "deny");
    let results = events_of(&result, "tool_result");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].payload["is_error"], true);
    assert!(
        results[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("not approved")
    );
}

#[tokio::test]
async fn yolo_runs_risky_tool_without_asking_and_allow_session_sticks() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let hooks = Scripted::new(vec![
        vec![
            StreamEvent::ToolCall {
                id: "c1".into(),
                name: "Bash".into(),
                args: serde_json::json!({"command": "printf yolo-ok"}),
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
    let mut history = vec![omnicode_providers::Message::user("echo")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert!(events_of(&result, "approval_requested").is_empty());
    let results = events_of(&result, "tool_result");
    assert_eq!(results.len(), 1);
    assert!(
        results[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("yolo-ok")
    );
}

#[tokio::test]
async fn allow_session_skips_later_approvals() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let bash = |id: &str, cmd: &str| {
        vec![
            StreamEvent::ToolCall {
                id: id.into(),
                name: "Bash".into(),
                args: serde_json::json!({"command": cmd}),
            },
            done_event(),
        ]
    };
    let hooks = Scripted::with_approvals(
        vec![
            bash("c1", "printf one"),
            bash("c2", "printf one"),
            vec![
                StreamEvent::TextDelta {
                    text: "done".into(),
                },
                done_event(),
            ],
        ],
        vec![ApprovalOutcome::AllowSession],
    );
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("two commands")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    // Only the first call asked; the second reused the exact-command approval.
    assert_eq!(events_of(&result, "approval_requested").len(), 1);
    assert_eq!(events_of(&result, "tool_result").len(), 2);
}

#[tokio::test]
async fn allow_session_does_not_approve_a_different_command() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let bash = |id: &str, cmd: &str| {
        vec![
            StreamEvent::ToolCall {
                id: id.into(),
                name: "Bash".into(),
                args: serde_json::json!({"command": cmd}),
            },
            done_event(),
        ]
    };
    let hooks = Scripted::with_approvals(
        vec![
            bash("c1", "printf one"),
            bash("c2", "printf two"),
            vec![
                StreamEvent::TextDelta {
                    text: "done".into(),
                },
                done_event(),
            ],
        ],
        vec![ApprovalOutcome::AllowSession, ApprovalOutcome::Deny],
    );
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("two commands")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    // The second, different command must ask again (fingerprint-scoped approval).
    assert_eq!(events_of(&result, "approval_requested").len(), 2);
    let results = events_of(&result, "tool_result");
    assert_eq!(results.len(), 2);
    assert_eq!(results[1].payload["is_error"], true);
}

#[tokio::test]
async fn step_cap_ends_the_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.max_steps = 2;
    cfg.permission_mode = "yolo".into();
    let loop_step = || {
        vec![
            StreamEvent::ToolCall {
                id: format!("c{}", 1),
                name: "Read".into(),
                args: serde_json::json!({"path": "missing.txt"}),
            },
            done_event(),
        ]
    };
    let hooks = Scripted::new(vec![loop_step(), loop_step(), loop_step()]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("loop")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::MaxSteps);
    assert_eq!(result.steps, 2);
}

#[tokio::test]
async fn unknown_tool_is_reported_as_error_result() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let hooks = Scripted::new(vec![
        vec![
            StreamEvent::ToolCall {
                id: "c1".into(),
                name: "NoSuchTool".into(),
                args: serde_json::json!({}),
            },
            done_event(),
        ],
        vec![StreamEvent::TextDelta { text: "ok".into() }, done_event()],
    ]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("x")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    let results = events_of(&result, "tool_result");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].payload["is_error"], true);
    assert!(
        results[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("unknown tool")
    );
}

#[tokio::test]
async fn model_error_records_note_and_fails() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let hooks = Scripted::new(vec![]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("x")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Failed);
    let notes = events_of(&result, "note");
    assert!(
        notes
            .iter()
            .any(|n| n.payload["phase"] == "model" && n.payload["error"].is_string())
    );
}
