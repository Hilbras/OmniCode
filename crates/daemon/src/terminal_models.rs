//! Request/response models of the terminal routes (spec 0054b).

use omnicode_pty::TerminalSnapshot;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `POST /api/v1/terminals`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalCreateBody {
    /// Program to run (default `/bin/sh`).
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    pub cwd: Option<String>,
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
    pub rows: Option<u16>,
    pub cols: Option<u16>,
}

/// `GET /api/v1/terminals`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalsResponse {
    pub terminals: Vec<TerminalSnapshot>,
}

/// `GET /api/v1/terminals/{id}/rows?start=&count=`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalRowsQuery {
    pub start: Option<usize>,
    pub count: Option<usize>,
}

/// `GET /api/v1/terminals/{id}/replay?offset=`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalReplayQuery {
    pub offset: Option<u64>,
}

/// `POST /api/v1/terminals/{id}/input`: `text` or `data_base64`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalInputBody {
    pub text: Option<String>,
    pub data_base64: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalInputResponse {
    pub written: usize,
}

/// `POST /api/v1/terminals/{id}/resize`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalResizeBody {
    pub rows: u16,
    pub cols: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalResizeResponse {
    pub rows: u16,
    pub cols: u16,
    /// The authoritative post-resize VT checkpoint.
    pub checkpoint: String,
}

/// `POST /api/v1/terminals/{id}/title`: `null` clears the user title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalTitleBody {
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalTitleResponse {
    pub title: Option<String>,
}

/// `POST /api/v1/terminals/{id}/tickets`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalTicketBody {
    /// `controller` (default) or `observer`.
    pub role: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalTicketResponse {
    pub ticket: String,
    pub expires_in_ms: u64,
}

/// `POST /api/v1/terminals/{id}/attach`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalAttachBody {
    pub ticket: String,
    /// Client identity; defaults to the request's client id.
    pub client: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalAttachResponse {
    /// `controller` or `observer`.
    pub role: String,
    pub snapshot: TerminalSnapshot,
}

/// `POST /api/v1/terminals/{id}/promote`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalPromoteBody {
    pub client: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalPromoteResponse {
    pub client: String,
    pub role: String,
    pub controller: Option<String>,
    pub observers: Vec<String>,
}

/// `DELETE /api/v1/terminals/{id}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerminalDeletedResponse {
    pub deleted: String,
}
