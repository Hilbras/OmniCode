//! Blocking approval/question waits used by the session runtime handlers.

use std::time::Duration;

use omnicode_sdk::approvals::{
    ApprovalDecision, ApprovalRequest, ApprovalResponse, QuestionAnswer, QuestionRequest,
};
use serde_json::Value;

use crate::contract::{
    ApprovalRequestFrame, ApprovalResolvedFrame, QuestionRequestFrame, QuestionResolvedFrame,
    ServerFrame,
};
use crate::service::broker::{
    ApprovalView, Broker, PendingApproval, PendingQuestion, QuestionView,
};
use crate::state::now_ms;

impl Broker {
    /// Ask connected interactive clients for an approval decision (blocking).
    pub fn approval(&self, session_id: &str, request: ApprovalRequest) -> ApprovalResponse {
        if !self.has_interactive() {
            return ApprovalResponse::deny("no interactive client connected");
        }
        let timeout_ms = self.inner.timeout_ms;
        let requested_at_ms = now_ms().max(0) as u64;
        let id = self.new_id("appr");
        let view = ApprovalView {
            id: id.clone(),
            session_id: session_id.to_string(),
            tool_call_id: request.tool_call_id,
            tool_name: request.tool_name,
            action: request.action,
            args: request.args,
            requested_at_ms,
            expires_at_ms: requested_at_ms + timeout_ms,
        };
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.inner
            .approvals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                id.clone(),
                PendingApproval {
                    view: view.clone(),
                    reply: tx,
                },
            );
        let delivered =
            self.broadcast_interactive(&ServerFrame::ApprovalRequest(ApprovalRequestFrame {
                request: view,
            }));
        if delivered == 0 {
            self.inner
                .approvals
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            return ApprovalResponse::deny("no interactive client connected");
        }
        match rx.recv_timeout(Duration::from_millis(timeout_ms)) {
            Ok(response) => response,
            Err(_) => {
                let removed = self
                    .inner
                    .approvals
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                if removed.is_some() {
                    self.remember_resolved(&id);
                    self.broadcast_interactive(&ServerFrame::ApprovalResolved(
                        ApprovalResolvedFrame {
                            id,
                            session_id: session_id.to_string(),
                            decision: ApprovalDecision::Deny,
                            reason: Some("approval timed out".into()),
                            decided_by: None,
                            timed_out: Some(true),
                        },
                    ));
                    ApprovalResponse::deny("approval timed out")
                } else {
                    rx.recv_timeout(Duration::from_millis(100))
                        .unwrap_or_else(|_| ApprovalResponse::deny("approval timed out"))
                }
            }
        }
    }

    /// Ask connected interactive clients a question (blocking).
    pub fn question(&self, session_id: &str, request: QuestionRequest) -> QuestionAnswer {
        if !self.has_interactive() {
            return QuestionAnswer::Unsupported;
        }
        let timeout_ms = self.inner.timeout_ms;
        let requested_at_ms = now_ms().max(0) as u64;
        let id = self.new_id("q");
        let view = QuestionView {
            id: id.clone(),
            session_id: session_id.to_string(),
            tool_call_id: request.tool_call_id,
            questions: request.questions,
            requested_at_ms,
            expires_at_ms: requested_at_ms + timeout_ms,
        };
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.inner
            .questions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                id.clone(),
                PendingQuestion {
                    view: view.clone(),
                    reply: tx,
                },
            );
        let delivered =
            self.broadcast_interactive(&ServerFrame::QuestionRequest(QuestionRequestFrame {
                request: view,
            }));
        if delivered == 0 {
            self.inner
                .questions
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            return QuestionAnswer::Unsupported;
        }
        match rx.recv_timeout(Duration::from_millis(timeout_ms)) {
            Ok(answer) => answer,
            Err(_) => {
                let removed = self
                    .inner
                    .questions
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                if removed.is_some() {
                    self.remember_resolved(&id);
                    self.broadcast_interactive(&ServerFrame::QuestionResolved(
                        QuestionResolvedFrame {
                            id,
                            session_id: session_id.to_string(),
                            dismissed: true,
                            answers: Value::Null,
                            decided_by: None,
                            timed_out: Some(true),
                            reason: None,
                        },
                    ));
                    QuestionAnswer::Dismissed
                } else {
                    rx.recv_timeout(Duration::from_millis(100))
                        .unwrap_or(QuestionAnswer::Dismissed)
                }
            }
        }
    }
}
