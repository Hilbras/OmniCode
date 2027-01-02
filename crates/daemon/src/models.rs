//! Typed HTTP response models: the schema source for the generated OpenAPI
//! document. Handlers build most responses as JSON; `tests/models.rs`
//! deserializes each live response into its model, so model and wire cannot
//! drift apart silently.

use omnicode_protocol::SessionMeta;
use omnicode_sdk::events::SdkEvent;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::identity::ClientIdentity;
use crate::service::{ApprovalView, QuestionView, WriterLease};

pub use crate::fs_models::*;
pub use crate::mcp_models::*;
pub use crate::settings_models::*;
pub use crate::terminal_models::*;
pub use crate::view_models::*;

/// `GET /healthz`, `GET /api/v1/health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Health {
    pub status: String,
    pub service: String,
}

/// Package/protocol/wire versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub package: String,
    pub protocol: String,
    pub wire: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApiFlags {
    pub v1: bool,
    pub v2: bool,
}

/// `GET /api/v1/meta`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    pub version: Version,
    pub api: ApiFlags,
    pub home: String,
    pub identity: ClientIdentity,
    pub grant: String,
    pub credential: String,
    pub started_at_ms: i64,
    pub capabilities: CapabilitiesView,
}

/// `GET /api/v2/meta`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MetaV2 {
    pub api_version: String,
    pub version: Version,
}

/// `POST /api/v1/shutdown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Shutdown {
    pub shutting_down: bool,
}

/// `POST /api/v1/auth/exchange`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExchangeResponse {
    pub grant: String,
    pub identity: ClientIdentity,
}

/// `GET /api/v1/auth/session`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionAuth {
    pub identity: ClientIdentity,
    pub grant: String,
    pub credential: String,
    pub session: bool,
}

/// `POST /api/v1/auth/logout`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LogoutResponse {
    pub logged_out: bool,
}

/// Main agent profile of a session, when one is loaded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AgentProfile {
    pub name: String,
    #[serde(default)]
    pub file: Option<String>,
}

/// Session view: `SessionMeta` flattened with daemon runtime state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SessionView {
    #[serde(flatten)]
    pub meta: SessionMeta,
    pub archived: bool,
    pub last_seq: u64,
    /// Unset until a permission mode is chosen for the session.
    pub permission_mode: Option<String>,
    pub plan_mode: bool,
    pub prompt_running: bool,
    pub profile: Option<AgentProfile>,
    pub lease: Option<WriterLease>,
}

/// `{session}` wrapper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionResponse {
    pub session: SessionView,
}

/// Session list entry: `SessionMeta` flattened with its archive flag (no
/// runtime state; `GET /sessions/{id}` returns the full `SessionView`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SessionSummary {
    #[serde(flatten)]
    pub meta: SessionMeta,
    pub archived: bool,
}

/// `GET /api/v{1,2}/sessions`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionListResponse {
    pub sessions: Vec<SessionSummary>,
}

/// Archive/restore result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionEventResponse {
    pub session: SessionView,
    pub event: SdkEvent,
}

/// `DELETE /api/v1/sessions/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeletedResponse {
    pub deleted: String,
}

/// `POST /sessions/{id}/undo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UndoResponse {
    pub seq: u64,
}

/// `GET /sessions/{id}/export` (the document itself is free-form).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportResponse {
    pub document: Value,
}

/// `POST /sessions/{id}/prompt` without `wait` (202).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromptAccepted {
    pub accepted: bool,
    pub session_id: String,
}

/// `POST /sessions/{id}/prompt` with `wait: true` (200; turn is free-form).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromptTurn {
    pub turn: Value,
}

/// Steer/cancel: the durable event they appended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventResponse {
    pub event: SdkEvent,
}

/// `POST /sessions/{id}/queue` (admission is the SDK's inbox record).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QueueResponse {
    pub session_id: String,
    pub admission: Value,
}

/// `POST /sessions/{id}/lease`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeaseResponse {
    pub session_id: String,
    pub lease: WriterLease,
}

/// `DELETE /sessions/{id}/lease`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReleaseResponse {
    pub session_id: String,
    pub released: bool,
}

/// `GET /sessions/{id}/messages` (entries are rendered transcript rows).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MessagesResponse {
    pub session_id: String,
    pub entries: Vec<TranscriptEntry>,
    pub next_after: u64,
    pub has_more: bool,
    pub last_seq: u64,
}

/// `GET /sessions/{id}/events`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventsResponse {
    pub session_id: String,
    pub events: Vec<SdkEvent>,
    pub next_after: u64,
    pub has_more: bool,
    pub last_seq: u64,
}

/// `GET /api/v1/approvals`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalsResponse {
    pub approvals: Vec<ApprovalView>,
}

/// `POST /api/v1/approvals/{id}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalResolvedResponse {
    pub resolved: bool,
    pub approval: ApprovalView,
}

/// `GET /api/v1/questions`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuestionsResponse {
    pub questions: Vec<QuestionView>,
}

/// `POST /api/v1/questions/{id}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuestionResolvedResponse {
    pub resolved: bool,
    pub question: QuestionView,
}

/// `POST /api/v1/ws/ticket`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TicketResponse {
    pub ticket: String,
    pub expires_in_ms: u64,
}
