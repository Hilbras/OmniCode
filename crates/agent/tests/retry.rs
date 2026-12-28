//! Model-call retry taxonomy tests (spec 0018a).

use std::sync::{Arc, Mutex};

use omnicode_agent::retry::RetryPolicy;
use omnicode_agent::{
    AgentConfig, AgentEvent, ApprovalOutcome, ApprovalPrompt, TurnHooks, TurnOutcome, run_turn,
};
use omnicode_providers::{
    Block, Message, ModelCallFailure, ModelRequest, RetryClass, Role, StopReason, StreamEvent,
};
use omnicode_tools::builtins::registry;
use serde_json::json;

struct RetryHooks {
    steps: Mutex<Vec<Result<Vec<StreamEvent>, String>>>,
    requests: Mutex<Vec<ModelRequest>>,
}

impl RetryHooks {
    fn new(steps: Vec<Result<Vec<StreamEvent>, String>>) -> Self {
        Self {
            steps: Mutex::new(steps),
            requests: Mutex::new(Vec::new()),
        }
    }
}

impl TurnHooks for RetryHooks {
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
                Err("no more scripted retry steps".to_string())
            } else {
                steps.remove(0)
            }
        };
        Box::pin(async move { next })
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
        stop: StopReason::EndTurn,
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

fn failure(class: RetryClass, message: &str) -> String {
    ModelCallFailure::new(class, message).encode()
}

fn failure_with_delay(class: RetryClass, message: &str, delay_ms: Option<u64>) -> String {
    ModelCallFailure::new(class, message)
        .with_retry_after_ms(delay_ms)
        .encode()
}

fn events_of<'a>(result: &'a omnicode_agent::TurnResult, kind: &str) -> Vec<&'a AgentEvent> {
    result.events.iter().filter(|e| e.kind == kind).collect()
}

async fn run(
    steps: Vec<Result<Vec<StreamEvent>, String>>,
    policy: RetryPolicy,
    max_steps: usize,
    history: &mut Vec<Message>,
) -> (omnicode_agent::TurnResult, RetryHooks) {
    let hooks = RetryHooks::new(steps);
    let mut cfg = AgentConfig::new("/tmp", "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.retry = policy;
    cfg.max_steps = max_steps;
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, history, &mut emits).await;
    (result, hooks)
}

#[tokio::test]
async fn pre_durable_retry_classes_keep_logical_step_and_succeed() {
    for class in [
        RetryClass::RateLimit,
        RetryClass::ProviderInternal,
        RetryClass::TransportUnsent,
        RetryClass::TransportUnknownDelivery,
        RetryClass::IncompleteStream,
    ] {
        let mut history = vec![Message::user("hi")];
        let (result, hooks) = run(
            vec![
                Err(failure(class, "transient failure")),
                Ok(text_step("ok")),
            ],
            RetryPolicy::no_wait(),
            1,
            &mut history,
        )
        .await;
        assert_eq!(result.outcome, TurnOutcome::Completed, "{class:?}");
        assert_eq!(result.steps, 1, "{class:?}");
        assert_eq!(hooks.requests.lock().unwrap().len(), 2, "{class:?}");
        assert_eq!(events_of(&result, "turn_step").len(), 1, "{class:?}");
        assert_eq!(
            events_of(&result, "assistant_message").len(),
            1,
            "{class:?}"
        );
        let retry = events_of(&result, "retry_scheduled");
        assert_eq!(retry.len(), 1, "{class:?}");
        assert_eq!(retry[0].payload["attempt"], 1);
        assert_eq!(retry[0].payload["error_class"], class.as_str());
        assert!(retry[0].payload["at"].as_i64().unwrap() >= 0);
        assert_eq!(retry[0].payload["step"], 1);
        assert_eq!(history.len(), 2);
    }
}

#[tokio::test]
async fn terminal_classes_do_not_retry() {
    for class in [
        RetryClass::Auth,
        RetryClass::InvalidRequest,
        RetryClass::Schema,
        RetryClass::ContentFilter,
        RetryClass::Unknown,
    ] {
        let mut history = vec![Message::user("hi")];
        let (result, hooks) = run(
            vec![Err(failure(class, "terminal"))],
            RetryPolicy::no_wait(),
            1,
            &mut history,
        )
        .await;
        assert_eq!(hooks.requests.lock().unwrap().len(), 1, "{class:?}");
        assert!(
            events_of(&result, "retry_scheduled").is_empty(),
            "{class:?}"
        );
        let notes = events_of(&result, "note");
        assert!(
            notes.iter().any(
                |n| n.payload["phase"] == "model" && n.payload["error_class"] == class.as_str()
            ),
            "{class:?}: {notes:?}"
        );
        assert_eq!(result.outcome, TurnOutcome::Failed);
    }
}

#[tokio::test]
async fn retry_budget_is_initial_plus_four() {
    let mut history = vec![Message::user("hi")];
    let steps = (0..10)
        .map(|_| Err(failure(RetryClass::RateLimit, "429")))
        .collect();
    let (result, hooks) = run(steps, RetryPolicy::no_wait(), 1, &mut history).await;
    assert_eq!(hooks.requests.lock().unwrap().len(), 5);
    let retries = events_of(&result, "retry_scheduled");
    let attempts: Vec<u64> = retries
        .iter()
        .map(|e| e.payload["attempt"].as_u64().unwrap())
        .collect();
    assert_eq!(attempts, vec![1, 2, 3, 4]);
    assert_eq!(result.steps, 1);
    let notes = events_of(&result, "note");
    assert!(notes.iter().any(|n| n.payload["retries_exhausted"] == true));
}

#[tokio::test]
async fn backoff_respects_provider_retry_delay() {
    let policy = RetryPolicy {
        max_retries: 2,
        base_delay_ms: 10,
        max_delay_ms: 100,
        jitter: false,
    };
    let mut history = vec![Message::user("hi")];
    let (result, hooks) = run(
        vec![
            Err(failure_with_delay(
                RetryClass::RateLimit,
                "slow down",
                Some(50),
            )),
            Err(failure(RetryClass::RateLimit, "again")),
            Ok(text_step("ok")),
        ],
        policy,
        1,
        &mut history,
    )
    .await;
    assert_eq!(hooks.requests.lock().unwrap().len(), 3);
    let retries = events_of(&result, "retry_scheduled");
    assert_eq!(retries.len(), 2);
    assert!(retries[0].payload["delay_ms"].as_u64().unwrap() >= 50);
    // Exponential base for retry 2: 10 * 2 = 20 (no provider delay).
    assert_eq!(retries[1].payload["delay_ms"], 20);
}

#[tokio::test]
async fn post_durable_incomplete_stream_preserves_partial_and_continues() {
    let partial = vec![StreamEvent::TextDelta {
        text: "half answer".into(),
    }];
    let incomplete = ModelCallFailure::new(RetryClass::IncompleteStream, "stream cut")
        .with_partial(partial)
        .encode();
    let mut history = vec![Message::user("question")];
    let (result, hooks) = run(
        vec![Err(incomplete), Ok(text_step("finish"))],
        RetryPolicy::no_wait(),
        1,
        &mut history,
    )
    .await;
    let requests = hooks.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let second = &requests[1].messages;
    assert!(
        second
            .iter()
            .any(|m| m.role == Role::Assistant && m.text().contains("half answer")),
        "{second:?}"
    );
    assert!(
        second
            .iter()
            .any(|m| m.role == Role::User && m.text().contains("interrupted mid-stream")),
        "{second:?}"
    );
    drop(requests);

    let assistants = events_of(&result, "assistant_message");
    assert_eq!(assistants.len(), 2);
    assert_eq!(assistants[0].payload["text"], "half answer");
    assert_eq!(assistants[0].payload["partial"], true);
    assert_eq!(assistants[1].payload["text"], "finish");
    assert_ne!(assistants[0].payload["id"], assistants[1].payload["id"]);
    let retries = events_of(&result, "retry_scheduled");
    assert_eq!(retries.len(), 1);
    assert_eq!(retries[0].payload["error_class"], "incomplete_stream");
    assert_eq!(retries[0].payload["durable"], true);
    assert!(
        events_of(&result, "reminder_injected")
            .iter()
            .any(|e| e.payload["source"] == "continuation")
    );
    assert_eq!(result.steps, 1);
    assert_eq!(history.len(), 4);
    assert_eq!(
        history.iter().map(|m| m.role).collect::<Vec<_>>(),
        vec![Role::User, Role::Assistant, Role::User, Role::Assistant]
    );
    assert!(history[1].text().contains("half answer"));
    assert!(history[2].text().contains("interrupted mid-stream"));
}

#[tokio::test]
async fn continuation_rejection_rebuilds_full_context_once_without_scheduled_retry() {
    let partial = vec![StreamEvent::TextDelta {
        text: "half".into(),
    }];
    let incomplete = ModelCallFailure::new(RetryClass::IncompleteStream, "cut")
        .with_partial(partial)
        .encode();
    let rejected = failure(RetryClass::InvalidRequest, "continuation rejected");
    let mut history = vec![Message::user("question")];
    let (result, hooks) = run(
        vec![
            Err(incomplete),
            Err(rejected),
            Ok(text_step("rebuilt answer")),
        ],
        RetryPolicy::no_wait(),
        1,
        &mut history,
    )
    .await;
    let requests = hooks.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(
        requests[1]
            .messages
            .iter()
            .any(|m| m.text().contains("interrupted mid-stream"))
    );
    // The rebuilt request drops the partial assistant + continuation and is
    // the original full context again.
    assert_eq!(requests[2].messages, vec![Message::user("question")]);
    drop(requests);
    let retries = events_of(&result, "retry_scheduled");
    assert_eq!(retries.len(), 1, "rebuild must not emit a scheduled retry");
    assert_eq!(retries[0].payload["error_class"], "incomplete_stream");
    let notes = events_of(&result, "note");
    assert!(
        notes.iter().any(|n| n.payload["rebuild"] == "full_context"),
        "{notes:?}"
    );
    assert_eq!(result.steps, 1);
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].role, Role::User);
    assert_eq!(history[1].role, Role::Assistant);
    assert!(history[1].text().contains("rebuilt answer"));
}

#[tokio::test]
async fn content_filter_finish_is_terminal_and_keeps_partial_text() {
    let stream = vec![
        StreamEvent::TextDelta {
            text: "blocked partial".into(),
        },
        StreamEvent::Done {
            stop: StopReason::ContentFilter,
        },
    ];
    let mut history = vec![Message::user("hi")];
    let (result, hooks) = run(vec![Ok(stream)], RetryPolicy::no_wait(), 2, &mut history).await;
    assert_eq!(hooks.requests.lock().unwrap().len(), 1);
    assert_eq!(result.outcome, TurnOutcome::ContentFilter);
    assert_eq!(result.steps, 1);
    assert!(events_of(&result, "retry_scheduled").is_empty());
    let assistants = events_of(&result, "assistant_message");
    assert_eq!(assistants.len(), 1);
    assert_eq!(assistants[0].payload["text"], "blocked partial");
    assert_eq!(history.len(), 2);
    assert!(matches!(history[1].blocks[0], Block::Text { .. }));
}

#[tokio::test]
async fn later_activity_clears_retry_state_for_the_next_step() {
    let mut history = vec![Message::user("hi")];
    let (result, hooks) = run(
        vec![
            Err(failure(RetryClass::RateLimit, "step1 transient")),
            Ok(tool_step(
                "c1",
                "Read",
                json!({"path": "/definitely/missing/file.txt"}),
            )),
            Err(failure(RetryClass::RateLimit, "step2 transient")),
            Ok(text_step("done")),
        ],
        RetryPolicy::no_wait(),
        2,
        &mut history,
    )
    .await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(result.steps, 2);
    assert_eq!(hooks.requests.lock().unwrap().len(), 4);
    let retries = events_of(&result, "retry_scheduled");
    assert_eq!(retries.len(), 2);
    assert_eq!(retries[0].payload["attempt"], 1);
    assert_eq!(retries[1].payload["attempt"], 1);
    assert_eq!(retries[0].payload["step"], 1);
    assert_eq!(retries[1].payload["step"], 2);
}
