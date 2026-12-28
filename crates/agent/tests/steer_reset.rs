//! Promoting user input resets the agent step allowance once per steer batch.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use omnicode_agent::{AgentConfig, AgentEvent, SteerInbox, TurnHooks, TurnOutcome, run_turn};
use omnicode_providers::{ModelRequest, StreamEvent};
use omnicode_tools::builtins::registry;

struct SteerOnStep {
    inbox: SteerInbox,
    fired: AtomicBool,
    steps: std::sync::Mutex<Vec<Vec<StreamEvent>>>,
}

impl TurnHooks for SteerOnStep {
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

    fn on_event(&self, event: &AgentEvent) {
        if event.kind == "turn_step" && !self.fired.swap(true, Ordering::SeqCst) {
            self.inbox.push_item("inbox-1", "keep going");
        }
    }
}

#[tokio::test]
async fn steer_batch_resets_step_allowance_once() {
    let dir = tempfile::tempdir().unwrap();
    let inbox = SteerInbox::new();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    cfg.max_steps = 1;
    cfg.steer = Some(inbox.clone());
    let text_step = |text: &str| {
        vec![
            StreamEvent::TextDelta { text: text.into() },
            StreamEvent::Done {
                stop: omnicode_providers::StopReason::EndTurn,
            },
        ]
    };
    let hooks = SteerOnStep {
        inbox,
        fired: AtomicBool::new(false),
        steps: std::sync::Mutex::new(vec![text_step("first"), text_step("second")]),
    };
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(result.steps, 1);
    let delivered: Vec<&AgentEvent> = result
        .events
        .iter()
        .filter(|e| e.kind == "steer_delivered")
        .collect();
    assert_eq!(delivered.len(), 1);
    assert_eq!(delivered[0].payload["text"], "keep going");
    assert_eq!(delivered[0].payload["inbox_item_ids"][0], "inbox-1");
    let assistants = result
        .events
        .iter()
        .filter(|e| e.kind == "assistant_message")
        .count();
    assert_eq!(assistants, 2);
}
