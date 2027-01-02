//! Typed response DTOs for surface, plugin and connection routes (WEB-02):
//! the generated contract now carries concrete shapes instead of `Value`.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use omnicode_pty::{ReplayRead, TerminalRows, TerminalSnapshot};
use omnicode_sdk::history::{HistoryStatus, TurnRecord};
use omnicode_sdk::memory::MemoryRecord;
use omnicode_sdk::plugins::InstalledPlugin;
use omnicode_sdk::search::SearchHit;
use omnicode_sdk::tasks::TaskRecord;
use omnicode_sdk::tools::CronJobView;

/// One rendered transcript row (`GET /messages`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TranscriptEntry {
    pub seq: u64,
    pub kind: String,
    pub role: String,
    pub ts: i64,
    pub text: String,
    pub payload: Value,
}

/// `GET /sessions/{id}/memory`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MemoryListResponse {
    pub enabled: bool,
    pub records: Vec<MemoryRecord>,
    pub truncated: bool,
}

/// `GET /sessions/{id}/memory/{memory}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MemoryRecordResponse {
    pub record: MemoryRecord,
}

/// Confirm/forget result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MemoryMutationResponse {
    pub outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub record: MemoryRecord,
}

/// `GET /sessions/{id}/tasks`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TasksResponse {
    pub tasks: Vec<TaskRecord>,
}

/// `POST /sessions/{id}/tasks/{task}/stop`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskStopResponse {
    pub stopped: bool,
}

/// `GET /sessions/{id}/cron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CronListResponse {
    pub jobs: Vec<CronJobView>,
    pub next_fire_at: Option<String>,
}

/// `DELETE /sessions/{id}/cron/{job}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CronDeletedResponse {
    pub deleted: String,
}

/// `GET /sessions/{id}/history`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistoryResponse {
    pub turns: Vec<TurnRecord>,
    pub total: usize,
    pub status: HistoryStatus,
}

/// `GET /sessions/{id}/history/{turn}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistoryTurnResponse {
    pub turn: Option<u64>,
    pub diff: String,
}

/// `POST /sessions/{id}/history/{turn}/restore`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistoryRestoreResponse {
    pub turn_seq: u64,
    pub files: usize,
    pub outcomes: BTreeMap<String, String>,
    pub text: String,
}

/// `GET /sessions/{id}/runtime`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RuntimeView {
    pub session_id: String,
    pub prompt_running: bool,
    pub permission_mode: Option<String>,
    pub plan_mode: bool,
    pub last_seq: Option<u64>,
}

/// `GET /api/v1/plugins` and mutations returning the refreshed list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginsResponse {
    pub plugins: Vec<InstalledPlugin>,
    pub diagnostics: Vec<String>,
    pub engine_host_version: String,
}

/// One configured provider in `GET /api/v1/connections`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectionProvider {
    pub id: String,
    pub label: String,
    pub configured: bool,
    pub has_key: bool,
    pub denied: bool,
    pub base_url: String,
}

/// One MCP server in `GET /api/v1/connections`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectionMcp {
    pub name: String,
    pub transport: String,
    pub enabled: bool,
    pub auth: Option<String>,
    pub oauth: Option<Value>,
    pub pending: bool,
}

/// Managed-account summary in `GET /api/v1/connections`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectionAccount {
    pub region: String,
    pub base_url: String,
    pub has_token: bool,
    pub has_api_key: bool,
}

/// `GET /api/v1/connections`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectionsResponse {
    pub providers: Vec<ConnectionProvider>,
    pub mcp: Vec<ConnectionMcp>,
    pub account: Option<ConnectionAccount>,
}

/// Typed terminal snapshot wrapper (snapshot fields stay owned by the PTY crate).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct TerminalSnapshotView(pub TerminalSnapshot);

/// `GET /api/v1/terminals/{id}/rows`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct TerminalRowsView(pub TerminalRows);

/// `GET /api/v1/terminals/{id}/replay`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct TerminalReplayView(pub ReplayRead);

/// `POST /api/v1/terminals/{id}/detach`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalDetachedResponse {
    pub detached: bool,
}

/// `GET /api/v1/search` hits (typed search rows).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchHitsResponse {
    pub hits: Vec<SearchHit>,
}

/// One pending durable queue item (`GET /sessions/{id}/queue`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QueueItemView {
    pub item_id: String,
    pub kind: String,
    pub text: Option<String>,
    pub payload: Value,
    pub resume: bool,
    pub seq: u64,
    pub status: String,
    pub delivered_seq: Option<u64>,
}

/// `GET /sessions/{id}/queue`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QueueListResponse {
    pub items: Vec<QueueItemView>,
}

/// `GET|POST|PATCH /sessions/{id}/goal`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GoalResponse {
    pub goal: Option<omnicode_sdk::tools::goal::GoalState>,
}

/// `GET /api/v1/workspaces`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceView {
    pub work_dir: String,
    pub session_count: usize,
    pub archived_count: usize,
}

/// `GET /api/v1/workspaces`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspacesResponse {
    pub workspaces: Vec<WorkspaceView>,
}

/// `GET /api/v1/account`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AccountStatusResponse {
    pub region: String,
    pub oauth_host: String,
    pub base_url: String,
    pub has_token: bool,
    pub has_api_key: bool,
}

/// Device-login progress view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AccountLoginView {
    pub login_id: String,
    /// `pending` | `complete` | `failed`
    pub status: String,
    pub user_code: Option<String>,
    pub verification_uri: Option<String>,
    pub verification_uri_complete: Option<String>,
    pub expires_in: Option<u64>,
    pub error: Option<String>,
}

/// `POST /api/v1/account/logout`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AccountLogoutResponse {
    pub logged_out: bool,
}

/// `GET /api/v1/account/userinfo`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AccountUserInfoResponse {
    pub user_id: String,
    pub nickname: String,
    pub status: String,
    pub region: String,
    pub user_level: i64,
    pub user_level_name: String,
    pub domain: i64,
    pub domain_name: String,
    pub email: Option<String>,
    pub username: Option<String>,
}

/// `GET /api/v1/account/usage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AccountUsageResponse {
    pub usages: Value,
    pub booster_wallet: Option<Value>,
}

/// Capability flags advertised by `GET /api/v1/meta` so clients hide
/// unavailable surfaces instead of surfacing dead controls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilitiesView {
    pub terminals: bool,
    pub plugins: bool,
    pub mcp: bool,
    pub account: bool,
    pub compact: bool,
    pub goals: bool,
    pub btw: bool,
    pub browser: bool,
    pub remote_control: bool,
    pub web_ui: bool,
}
