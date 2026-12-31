//! Typed request/response models of the MCP routes (spec 0025d, `/api/v2/mcp`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One server of `<home>/mcp.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct McpServerView {
    pub name: String,
    /// `stdio` | `http` | `sse`.
    pub transport: String,
    pub enabled: bool,
    /// Command with arguments, or the URL.
    pub target: String,
    /// `oauth` when the server authenticates that way.
    pub auth: Option<String>,
    /// Token status for remote servers (`has_tokens`, `expired`, …).
    pub oauth: Option<Value>,
    /// A login is waiting for the browser callback.
    pub pending: bool,
}

/// `GET /api/v2/mcp`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct McpServersResponse {
    pub servers: Vec<McpServerView>,
}

/// `POST /api/v2/mcp`: a server entry in the `mcp.json` shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct McpServerBody {
    pub name: String,
    /// Same JSON as one `mcpServers.<name>` entry.
    pub config: Value,
}

/// `PATCH /api/v2/mcp/{name}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct McpPatchBody {
    pub enabled: Option<bool>,
    /// Replaces the server entry when present.
    pub config: Option<Value>,
}

/// `DELETE /api/v2/mcp/{name}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct McpDeletedResponse {
    pub deleted: String,
}

/// `POST /api/v2/mcp/{name}/test`: never an HTTP error; `ok` carries the result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct McpTestResult {
    pub name: String,
    pub ok: bool,
    pub error: Option<String>,
    pub tools: Vec<Value>,
    pub latency_ms: u64,
    pub oauth: Option<Value>,
}

/// `POST /api/v2/mcp/{name}/auth`: the URL to open in a browser.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct McpAuthStart {
    pub authorization_url: String,
    pub expires_in_ms: u64,
}

/// `GET /api/v2/mcp/{name}/auth`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct McpAuthStatus {
    pub name: String,
    /// The server uses OAuth.
    pub configured: bool,
    pub oauth: Option<Value>,
    pub pending: bool,
}
