//! `Lsp` host port types (spec 0021g): request/result shapes and the
//! object-safe async trait injected into `ToolContext.lsp_port`.

use async_trait::async_trait;

/// Code-intelligence operations supported by the `Lsp` tool (spec 0021g).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LspOperation {
    Diagnostics,
    Hover,
    Definition,
    References,
    DocumentSymbols,
    WorkspaceSymbols,
}

impl LspOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            LspOperation::Diagnostics => "diagnostics",
            LspOperation::Hover => "hover",
            LspOperation::Definition => "definition",
            LspOperation::References => "references",
            LspOperation::DocumentSymbols => "document_symbols",
            LspOperation::WorkspaceSymbols => "workspace_symbols",
        }
    }
}

/// One `Lsp` tool request handed to the host port. `line`/`character` are
/// zero-based LSP positions (the tool converts 1-based model arguments).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LspRequest {
    pub operation: LspOperation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

/// Result of one LSP operation, including rendered model-facing text.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LspResult {
    pub text: String,
    #[serde(default)]
    pub server: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub count: usize,
    #[serde(default)]
    pub truncated: bool,
}

#[async_trait]
pub trait LspPort: Send + Sync {
    /// Execute one language-server operation; typed/unavailable errors are
    /// returned as model-facing strings.
    async fn request(&self, _request: LspRequest) -> Result<LspResult, String> {
        Err("lsp port unavailable".into())
    }

    /// Release pooled language-server processes when the host shuts down.
    async fn shutdown(&self) {}
}
