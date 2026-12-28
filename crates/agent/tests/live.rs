//! Agent cancellation, live event forwarding, and permission-mode semantics.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use omnicode_agent::{
    AgentConfig, AgentEvent, ApprovalOutcome, ApprovalPrompt, TurnHooks, TurnOutcome, run_turn,
};
use omnicode_providers::{ModelRequest, StreamEvent, Usage};
use omnicode_tools::builtins::registry;

struct Scripted {
    steps: std::sync::Mutex<Vec<Vec<StreamEvent>>>,
    approvals: std::sync::Mutex<Vec<ApprovalOutcome>>,
    calls: AtomicUsize,
}

impl Scripted {
    fn new(steps: Vec<Vec<StreamEvent>>) -> Self {
        Self {
            steps: std::sync::Mutex::new(steps),
            approvals: std::sync::Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
        }
    }
    fn with_approvals(steps: Vec<Vec<StreamEvent>>, approvals: Vec<ApprovalOutcome>) -> Self {
        Self {
            approvals: std::sync::Mutex::new(approvals),
            ..Self::new(steps)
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
        self.calls.fetch_add(1, Ordering::SeqCst);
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

fn usage_event() -> StreamEvent {
    StreamEvent::Usage(Usage {
        input_tokens: 10,
        output_tokens: 5,
        ..Default::default()
    })
}

fn events_of<'a>(result: &'a omnicode_agent::TurnResult, kind: &str) -> Vec<&'a AgentEvent> {
    result.events.iter().filter(|e| e.kind == kind).collect()
}

// --- cancellation + live event forwarding ---

struct LiveHooks {
    seen: std::sync::Mutex<Vec<AgentEvent>>,
    steps: std::sync::Mutex<Vec<Vec<StreamEvent>>>,
    cancel_after_step: Option<omnicode_agent::CancelToken>,
    calls: AtomicUsize,
}

impl TurnHooks for LiveHooks {
    fn model_call(
        &self,
        _request: ModelRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>,
    > {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        if n == 0
            && let Some(token) = &self.cancel_after_step
        {
            token.cancel();
        }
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

    fn on_event(&self, event: &AgentEvent) {
        self.seen.lock().unwrap().push(event.clone());
    }
}

#[tokio::test]
async fn live_hook_sees_events_in_order_before_turn_returns() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let hooks = LiveHooks {
        seen: std::sync::Mutex::new(Vec::new()),
        steps: std::sync::Mutex::new(vec![vec![
            StreamEvent::TextDelta { text: "hi".into() },
            usage_event(),
            done_event(),
        ]]),
        cancel_after_step: None,
        calls: AtomicUsize::new(0),
    };
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("x")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    let seen = hooks.seen.lock().unwrap();
    let kinds: Vec<&str> = seen.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(
        kinds,
        vec!["turn_step", "assistant_delta", "assistant_message", "note"],
        "{kinds:?}"
    );
    // Live events match the returned set plus the terminal note.
    assert!(emits.len() >= seen.len());
}

#[tokio::test]
async fn cancel_token_stops_before_model_call() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = AgentConfig::new(dir.path(), "test-model");
    let token = cfg.cancel.clone();
    token.cancel();
    let hooks = Scripted::new(vec![vec![
        StreamEvent::TextDelta {
            text: "never".into(),
        },
        done_event(),
    ]]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("x")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Cancelled);
    assert_eq!(result.steps, 0);
    assert_eq!(hooks.calls.load(Ordering::SeqCst), 0);
    assert!(
        emits
            .iter()
            .any(|e| e.kind == "note" && e.payload["turn_outcome"] == "cancelled")
    );
}

#[tokio::test]
async fn cancel_during_model_call_wins_the_race() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = AgentConfig::new(dir.path(), "test-model");
    let token = cfg.cancel.clone();
    let hooks = LiveHooks {
        seen: std::sync::Mutex::new(Vec::new()),
        steps: std::sync::Mutex::new(vec![vec![done_event()]]),
        cancel_after_step: Some(token),
        calls: AtomicUsize::new(0),
    };
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("x")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    // The token was cancelled while the model call was being polled.
    assert_eq!(result.outcome, TurnOutcome::Cancelled);
}

#[tokio::test]
async fn auto_mode_allows_routine_edits_and_asks_for_destructive_bash() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    let file = dir.path().join("out.txt");
    let hooks = Scripted::with_approvals(
        vec![
            vec![
                StreamEvent::ToolCall {
                    id: "w1".into(),
                    name: "Write".into(),
                    args: serde_json::json!({"path": file.to_string_lossy(), "content": "ok"}),
                },
                done_event(),
            ],
            vec![
                StreamEvent::ToolCall {
                    id: "b1".into(),
                    name: "Bash".into(),
                    args: serde_json::json!({"command": "printf nope"}),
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
    let mut history = vec![omnicode_providers::Message::user("write then bash")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    // Routine Write ran without asking; destructive Bash asked and was denied.
    assert_eq!(events_of(&result, "approval_requested").len(), 1);
    assert_eq!(
        events_of(&result, "approval_requested")[0].payload["tool_name"],
        "Bash"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "ok");
}

#[tokio::test]
async fn yolo_mode_runs_destructive_bash_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let hooks = Scripted::new(vec![
        vec![
            StreamEvent::ToolCall {
                id: "b1".into(),
                name: "Bash".into(),
                args: serde_json::json!({"command": "printf never-ask"}),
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
    let mut history = vec![omnicode_providers::Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert!(events_of(&result, "approval_requested").is_empty());
    assert!(
        events_of(&result, "tool_result")[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("never-ask")
    );
}
