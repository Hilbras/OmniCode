//! Server → client WebSocket frames: typed structs that serialize straight to
//! the wire (`contract.rs` parses the other direction).

use omnicode_pty::TerminalSnapshot;
use omnicode_sdk::approvals::ApprovalDecision;
use omnicode_sdk::events::SdkEvent;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::auth::ClientIdentity;
use crate::service::{ApprovalView, QuestionView};

/// `{"type":"pong","id"?:…}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PongFrame {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
}

/// `{"type":"subscribed","session_id","after","watermark","replay_count","following"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubscribedFrame {
    pub session_id: String,
    pub after: u64,
    pub watermark: u64,
    pub replay_count: usize,
    pub following: bool,
}

/// `{"type":"unsubscribed","session_id"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnsubscribedFrame {
    pub session_id: String,
}

/// `{"type":"event","session_id","event":SdkEvent}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventFrame {
    pub session_id: String,
    pub event: SdkEvent,
}

/// `{"type":"error","code","message","path"?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ErrorFrame {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// `{"type":"approval_request","request":ApprovalView}` — server → client request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalRequestFrame {
    pub request: ApprovalView,
}

/// `{"type":"approval_resolved",…}` — first decision, timeout or cancellation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalResolvedFrame {
    pub id: String,
    pub session_id: String,
    pub decision: ApprovalDecision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_by: Option<ClientIdentity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timed_out: Option<bool>,
}

/// `{"type":"question_request","request":QuestionView}` — server → client request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuestionRequestFrame {
    pub request: QuestionView,
}

/// `{"type":"question_resolved",…}` — first answer, dismissal, timeout or cancellation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuestionResolvedFrame {
    pub id: String,
    pub session_id: String,
    pub dismissed: bool,
    /// Answer map, or `null` when dismissed/timed out/cancelled.
    pub answers: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_by: Option<ClientIdentity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timed_out: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// JSON-encode a wire value, falling back to a valid `error` frame instead of
/// panicking or emitting an empty message (no panics on encode paths).
pub(crate) fn encode_or_fallback<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|error| {
        ServerFrame::Error(ErrorFrame {
            code: "internal".into(),
            message: format!("frame encoding failed: {error}"),
            path: None,
        })
        .to_text()
    })
}

/// Every server → client frame.
/// `{"type":"terminal_attached","terminal_id","role","snapshot"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalAttachedFrame {
    pub terminal_id: String,
    /// `controller` or `observer`.
    pub role: String,
    pub snapshot: TerminalSnapshot,
}

/// `{"type":"terminal_detached","terminal_id"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalDetachedFrame {
    pub terminal_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerFrame {
    Pong(PongFrame),
    Subscribed(SubscribedFrame),
    Unsubscribed(UnsubscribedFrame),
    Event(EventFrame),
    Error(ErrorFrame),
    ApprovalRequest(ApprovalRequestFrame),
    ApprovalResolved(ApprovalResolvedFrame),
    QuestionRequest(QuestionRequestFrame),
    QuestionResolved(QuestionResolvedFrame),
    TerminalAttached(TerminalAttachedFrame),
    TerminalDetached(TerminalDetachedFrame),
}

impl ServerFrame {
    /// The single JSON encode of a frame; callers share the resulting text.
    pub fn to_text(&self) -> String {
        encode_or_fallback(self)
    }
}
