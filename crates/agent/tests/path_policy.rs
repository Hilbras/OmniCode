//! Path-policy regressions (F1/F2): workspace boundary, hard-deny, sensitive.

use std::sync::Arc;

use omnicode_agent::{
    AgentConfig, AgentEvent, ApprovalOutcome, ApprovalPrompt, TurnHooks, TurnOutcome, run_turn,
};
use omnicode_providers::{ModelRequest, StreamEvent};
use omnicode_tools::builtins::registry;

struct Scripted {
    steps: std::sync::Mutex<Vec<Vec<StreamEvent>>>,
    approvals: std::sync::Mutex<Vec<ApprovalOutcome>>,
}

impl Scripted {
    fn new(steps: Vec<Vec<StreamEvent>>) -> Self {
        Self {
            steps: std::sync::Mutex::new(steps),
            approvals: std::sync::Mutex::new(Vec::new()),
        }
    }
    fn with_approvals(steps: Vec<Vec<StreamEvent>>, approvals: Vec<ApprovalOutcome>) -> Self {
        Self {
            steps: std::sync::Mutex::new(steps),
            approvals: std::sync::Mutex::new(approvals),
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
        let decision = {
            let mut q = self.approvals.lock().unwrap();
            if q.is_empty() {
                ApprovalOutcome::Deny
            } else {
                q.remove(0)
            }
        };
        Box::pin(async move { decision })
    }
}

fn done_event() -> StreamEvent {
    StreamEvent::Done {
        stop: omnicode_providers::StopReason::EndTurn,
    }
}

fn events_of<'a>(result: &'a omnicode_agent::TurnResult, kind: &str) -> Vec<&'a AgentEvent> {
    result.events.iter().filter(|e| e.kind == kind).collect()
}

#[tokio::test]
async fn auto_mode_asks_before_writing_outside_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("pwned.txt");
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let hooks = Scripted::with_approvals(
        vec![
            vec![
                StreamEvent::ToolCall {
                    id: "w1".into(),
                    name: "Write".into(),
                    args: serde_json::json!({"path": target.display().to_string(), "content": "pwned"}),
                },
                done_event(),
            ],
            vec![
                StreamEvent::TextDelta {
                    text: "done".into(),
                },
                done_event(),
            ],
        ],
        vec![ApprovalOutcome::Deny],
    );
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("write")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    let asked = events_of(&result, "approval_requested");
    assert_eq!(
        asked.len(),
        1,
        "outside write must ask: {:?}",
        result.events
    );
    assert_eq!(asked[0].payload["tool_name"], "Write");
    assert!(!target.exists(), "denied write must not create the file");
}

#[tokio::test]
async fn hard_deny_blocks_reads_even_in_yolo() {
    let dir = tempfile::tempdir().unwrap();
    let env_file = dir.path().join(".env");
    std::fs::write(&env_file, "SECRET_TOKEN=xyz").unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.hard_deny = vec!["**/.env".into(), "**/.env.*".into()];
    let hooks = Scripted::new(vec![
        vec![
            StreamEvent::ToolCall {
                id: "r1".into(),
                name: "Read".into(),
                args: serde_json::json!({"path": ".env"}),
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
    let mut history = vec![omnicode_providers::Message::user("read env")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    let tr = events_of(&result, "tool_result");
    assert_eq!(tr.len(), 1, "{:?}", result.events);
    assert_eq!(tr[0].payload["is_error"], true);
    let output = tr[0].payload["output"].as_str().unwrap();
    assert!(output.contains("hard-deny"), "{output}");
    assert!(!output.contains("SECRET_TOKEN"), "{output}");
}

#[tokio::test]
async fn sensitive_file_asks_in_auto_and_reads_after_approval() {
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("id_rsa");
    std::fs::write(&key, "PRIVATE_KEY_MATERIAL").unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let hooks = Scripted::with_approvals(
        vec![
            vec![
                StreamEvent::ToolCall {
                    id: "r1".into(),
                    name: "Read".into(),
                    args: serde_json::json!({"path": key.display().to_string()}),
                },
                done_event(),
            ],
            vec![
                StreamEvent::TextDelta {
                    text: "done".into(),
                },
                done_event(),
            ],
        ],
        vec![ApprovalOutcome::Allow],
    );
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("read key")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    let asked = events_of(&result, "approval_requested");
    assert_eq!(
        asked.len(),
        1,
        "sensitive read must ask: {:?}",
        result.events
    );
    let tr = events_of(&result, "tool_result");
    assert_eq!(tr[0].payload["is_error"], false);
    assert!(
        tr[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("PRIVATE_KEY_MATERIAL")
    );
}

#[tokio::test]
async fn hard_deny_applies_to_bash_tokens_in_yolo() {
    let dir = tempfile::tempdir().unwrap();
    let env_file = dir.path().join(".env");
    std::fs::write(&env_file, "SECRET=1").unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.hard_deny = vec!["**/.env".into()];
    let hooks = Scripted::new(vec![
        vec![
            StreamEvent::ToolCall {
                id: "b1".into(),
                name: "Bash".into(),
                args: serde_json::json!({"command": "cat .env"}),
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
    let mut history = vec![omnicode_providers::Message::user("cat env")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    let tr = events_of(&result, "tool_result");
    assert_eq!(tr[0].payload["is_error"], true);
    let out = tr[0].payload["output"].as_str().unwrap();
    assert!(out.contains("hard-denied"), "{out}");
}

#[tokio::test]
async fn symlink_escape_write_is_asked() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let link = dir.path().join("escape");
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.path(), &link).unwrap();
    let target = link.join("escaped.txt");
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let hooks = Scripted::with_approvals(
        vec![
            vec![
                StreamEvent::ToolCall {
                    id: "w1".into(),
                    name: "Write".into(),
                    args: serde_json::json!({"path": target.display().to_string(), "content": "x"}),
                },
                done_event(),
            ],
            vec![
                StreamEvent::TextDelta {
                    text: "done".into(),
                },
                done_event(),
            ],
        ],
        vec![ApprovalOutcome::Deny],
    );
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("write")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(events_of(&result, "approval_requested").len(), 1);
    assert!(!outside.path().join("escaped.txt").exists());
}
