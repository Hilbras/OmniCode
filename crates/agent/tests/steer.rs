//! Mid-turn steer tests: steered text is injected as a user message at the
//! next model step, and a steer arriving during the final model call keeps
//! the turn running.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use omnicode_agent::{
    AgentConfig, ApprovalOutcome, ApprovalPrompt, SteerInbox, TurnHooks, TurnOutcome, run_turn,
};
use omnicode_providers::{ModelRequest, StreamEvent};
use omnicode_tools::builtins::registry;

struct Scripted {
    steps: std::sync::Mutex<Vec<Vec<StreamEvent>>>,
    requests: std::sync::Mutex<Vec<ModelRequest>>,
    calls: AtomicUsize,
}

impl Scripted {
    fn new(steps: Vec<Vec<StreamEvent>>) -> Self {
        Self {
            steps: std::sync::Mutex::new(steps),
            requests: std::sync::Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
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
        self.calls.fetch_add(1, Ordering::SeqCst);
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

fn text_step(text: &str) -> Vec<StreamEvent> {
    vec![StreamEvent::TextDelta { text: text.into() }, done()]
}

fn tool_step(id: &str, name: &str, args: serde_json::Value) -> Vec<StreamEvent> {
    vec![
        StreamEvent::ToolCall {
            id: id.into(),
            name: name.into(),
            args,
        },
        done(),
    ]
}

#[tokio::test]
async fn steered_text_is_injected_at_the_next_step_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let inbox = SteerInbox::new();
    // Steer arrives while the first step is "in flight": push from a hook by
    // steering before the turn starts won't drain until the loop top, so push
    // inside the first tool call's execution window instead by using a
    // pre-seeded inbox: the loop drains at the top of iteration 1 only if
    // present before the first check. Here we verify the between-steps case:
    // seed after step 1 via a wrapper hook.
    struct SteerAfterFirst {
        inner: Scripted,
        inbox: SteerInbox,
    }
    impl TurnHooks for SteerAfterFirst {
        fn model_call(
            &self,
            request: ModelRequest,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>,
        > {
            if self.inner.calls.load(Ordering::SeqCst) == 1 {
                self.inbox.push("steered message");
            }
            self.inner.model_call(request)
        }
        fn approve(
            &self,
            prompt: ApprovalPrompt,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ApprovalOutcome> + Send + '_>>
        {
            self.inner.approve(prompt)
        }
    }
    let hooks = SteerAfterFirst {
        inner: Scripted::new(vec![
            tool_step(
                "c1",
                "Read",
                serde_json::json!({"path": dir.path().join("x.txt").to_string_lossy()}),
            ),
            text_step("done"),
            text_step("done after steer"),
        ]),
        inbox: inbox.clone(),
    };
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.steer = Some(inbox.clone());
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    // The second model request saw the steered message as a user message.
    let requests = hooks.inner.requests.lock().unwrap();
    let last = requests.last().unwrap();
    let has_steered = last.messages.iter().any(|m| {
        m.role == omnicode_providers::Role::User
            && m.blocks.iter().any(|b| matches!(b, omnicode_providers::Block::Text { text } if text == "steered message"))
    });
    assert!(has_steered, "{:?}", last.messages);
    assert!(!inbox.has_pending());
}

#[tokio::test]
async fn steer_during_final_answer_keeps_the_turn_running() {
    let dir = tempfile::tempdir().unwrap();
    let inbox = SteerInbox::new();
    struct SteerOnLast {
        inner: Scripted,
        inbox: SteerInbox,
    }
    impl TurnHooks for SteerOnLast {
        fn model_call(
            &self,
            request: ModelRequest,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>,
        > {
            // Push during the *first* text-only response so the loop's
            // "no tool calls" branch sees pending steer input.
            if self.inner.calls.load(Ordering::SeqCst) == 0 {
                self.inbox.push("late steer");
            }
            self.inner.model_call(request)
        }
        fn approve(
            &self,
            prompt: ApprovalPrompt,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ApprovalOutcome> + Send + '_>>
        {
            self.inner.approve(prompt)
        }
    }
    let hooks = SteerOnLast {
        inner: Scripted::new(vec![text_step("first answer"), text_step("second answer")]),
        inbox: inbox.clone(),
    };
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.steer = Some(inbox.clone());
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(
        hooks.inner.calls.load(Ordering::SeqCst),
        2,
        "turn must continue after late steer"
    );
    let messages: Vec<_> = result
        .events
        .iter()
        .filter(|e| e.kind == "assistant_message")
        .collect();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].payload["text"], "second answer");
}
