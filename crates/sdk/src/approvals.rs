//! Approval + question interaction types (approval handler callbacks).

use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A pending approval request for a tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalRequest {
    pub tool_call_id: String,
    pub tool_name: String,
    /// Human-readable description of what will happen.
    pub action: String,
    pub args: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<u64>,
}

/// What the user decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecision {
    Allow,
    AllowSession,
    Deny,
}

/// Decision plus optional reason.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalResponse {
    pub decision: ApprovalDecision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl ApprovalResponse {
    pub fn allow() -> Self {
        Self {
            decision: ApprovalDecision::Allow,
            reason: None,
        }
    }
    pub fn allow_session() -> Self {
        Self {
            decision: ApprovalDecision::AllowSession,
            reason: None,
        }
    }
    pub fn deny(reason: impl Into<String>) -> Self {
        Self {
            decision: ApprovalDecision::Deny,
            reason: Some(reason.into()),
        }
    }
    pub fn is_allowed(&self) -> bool {
        self.decision != ApprovalDecision::Deny
    }
}

/// Callback invoked when the agent needs approval.
pub type ApprovalHandler = Arc<dyn Fn(ApprovalRequest) -> ApprovalResponse + Send + Sync>;

pub use omnicode_tools::question::{QuestionAnswer, QuestionItem, QuestionOption, QuestionRequest};

/// Callback invoked for user questions (blocking; the host shows a dialog and
/// returns the answers or a dismissal). `None` means the client cannot ask.
pub type QuestionHandler = omnicode_tools::question::QuestionCallback;

/// Default headless handler: deny everything (fail closed).
pub fn deny_all(_req: ApprovalRequest) -> ApprovalResponse {
    ApprovalResponse::deny("headless session: approvals not enabled")
}
