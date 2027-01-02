//! Types of the FS, workspace, upload and search routes (spec 0025e R42–R45).

use omnicode_sdk::search::SearchHit;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `GET /api/v1/sessions/{id}/fs?path=`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FsEntry {
    pub name: String,
    /// Workspace-relative, slash-separated.
    pub path: String,
    /// `dir` | `file` | `symlink` | `other`.
    pub kind: String,
    pub size: u64,
    /// Matches the sensitive-file patterns (`.env`, keys, credentials).
    pub sensitive: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FsListResponse {
    pub path: String,
    pub entries: Vec<FsEntry>,
    /// More than 2000 entries: the listing stopped.
    pub truncated: bool,
}

/// `?path=` of the FS list route (`None` = workspace root).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FsListQuery {
    pub path: Option<String>,
}

/// `GET /api/v1/sessions/{id}/fs/file?path=`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FsReadQuery {
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FsReadResponse {
    pub path: String,
    pub bytes: usize,
    /// UTF-8 text (binary files are refused).
    pub content: String,
}

/// `PUT /api/v1/sessions/{id}/fs/file`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FsWriteBody {
    pub path: String,
    pub content: String,
    /// Required to replace an existing file.
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FsWriteResponse {
    pub path: String,
    pub bytes: usize,
}

/// `GET|POST /api/v1/sessions/{id}/workspaces`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceResponse {
    pub work_dir: String,
    /// Effective roots: config `[workspace] additional_dirs` + project-local.
    pub additional_dirs: Vec<String>,
    /// Raw `.omnicode/local.toml` entries (`/add-dir` writes here).
    pub local_dirs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceBody {
    pub path: String,
}

/// `DELETE /api/v1/sessions/{id}/workspaces?path=`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceQuery {
    pub path: String,
}

/// `POST /api/v1/sessions/{id}/uploads` (base64 file body).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UploadBody {
    pub name: String,
    /// Standard base64 of the file bytes (decoded size capped at 8 MiB).
    pub data_base64: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UploadView {
    pub id: String,
    pub name: String,
    pub bytes: usize,
    /// Download path (`/api/v1/sessions/{id}/uploads/{id}`).
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UploadsResponse {
    pub uploads: Vec<UploadView>,
}

/// `GET /api/v1/search` query.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchParams {
    /// Text query (required).
    pub text: Option<String>,
    pub session_id: Option<String>,
    pub agent_id: Option<String>,
    /// Matches the session `work_dir`.
    pub project: Option<String>,
    /// `user` | `assistant` | `tool`.
    pub kind: Option<String>,
    pub since_ms: Option<i64>,
    pub until_ms: Option<i64>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}

/// `GET /api/v1/search`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchResponse {
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub total: Option<u64>,
    pub has_more: bool,
    /// False when a scan budget clipped the result set (`reason` says why).
    pub complete: bool,
    pub reason: Option<String>,
    pub offset: usize,
    pub limit: usize,
    /// Unindexed live-tail hits merged from open sessions.
    pub live_tail: usize,
}

/// `GET /api/v1/sessions/{id}/memory` query.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MemoryListQuery {
    pub scope: Option<String>,
    pub status: Option<String>,
    pub limit: Option<usize>,
}

/// Confirm/forget bodies.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MemoryConfirmBody {}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MemoryForgetBody {
    pub reason: Option<String>,
}

/// `GET /api/v1/sessions/{id}/tasks` query.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskQuery {
    pub active_only: Option<bool>,
    pub limit: Option<usize>,
}

/// `POST /api/v1/sessions/{id}/cron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CronAddBody {
    pub schedule: String,
    pub prompt: String,
    #[serde(default)]
    pub recurring: Option<bool>,
}

/// `GET /api/v1/sessions/{id}/history` query.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistoryQuery {
    pub limit: Option<usize>,
}

/// `POST /api/v1/plugins` (install from a local directory).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginInstallBody {
    pub source_dir: String,
}

/// `PATCH /api/v1/plugins/{id}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginEnableBody {
    pub enabled: bool,
}

/// `GET|PUT /api/v1/gui/state`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuiStateResponse {
    pub values: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuiStateBody {
    pub values: Value,
}

/// `GET|PUT /api/v1/gui/state/{key}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuiValueResponse {
    pub key: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuiValueBody {
    pub value: Value,
}

/// `GET /api/v1/debug/sessions/{id}/events|transcript`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DebugEventsQuery {
    pub limit: Option<usize>,
}

/// `GET /api/v1/debug/models`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DebugModelQuery {
    pub provider: String,
    pub model: String,
}
