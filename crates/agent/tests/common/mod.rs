//! Shared agent test harness: scripted model hooks + event helpers.

use std::sync::atomic::{AtomicUsize, Ordering};

use omnicode_agent::{AgentEvent, ApprovalOutcome, ApprovalPrompt, TurnHooks};
use omnicode_providers::{ModelRequest, StreamEvent, Usage};

pub struct Scripted {
    /// Each step yields the stream events for one model call.
    pub steps: std::sync::Mutex<Vec<Vec<StreamEvent>>>,
    pub approvals: std::sync::Mutex<Vec<ApprovalOutcome>>,
    pub calls: AtomicUsize,
    pub requests: std::sync::Mutex<Vec<ModelRequest>>,
}

impl Scripted {
    pub fn new(steps: Vec<Vec<StreamEvent>>) -> Self {
        Self {
            steps: std::sync::Mutex::new(steps),
            approvals: std::sync::Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
            requests: std::sync::Mutex::new(Vec::new()),
        }
    }

    pub fn with_approvals(steps: Vec<Vec<StreamEvent>>, approvals: Vec<ApprovalOutcome>) -> Self {
        Self {
            approvals: std::sync::Mutex::new(approvals),
            ..Self::new(steps)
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

pub fn done_event() -> StreamEvent {
    StreamEvent::Done {
        stop: omnicode_providers::StopReason::EndTurn,
    }
}

pub fn usage_event() -> StreamEvent {
    StreamEvent::Usage(Usage {
        input_tokens: 10,
        output_tokens: 5,
        ..Default::default()
    })
}

pub fn events_of<'a>(result: &'a omnicode_agent::TurnResult, kind: &str) -> Vec<&'a AgentEvent> {
    result.events.iter().filter(|e| e.kind == kind).collect()
}
