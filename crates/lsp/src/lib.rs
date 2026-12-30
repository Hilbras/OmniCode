//! OmniCode LSP client pool: JSON-RPC over stdio, language-server defaults and
//! one-shot code-intelligence operations (spec 0021g).
//!
//! The crate is a leaf (no OmniCode dependencies). `ToolContext::lsp_port`
//! in `omnicode-tools` is the host seam; the SDK wraps [`pool::LspPool`] in its
//! `LspPort` implementation.

pub mod client;
pub mod config;
pub mod format;
pub mod pool;
pub mod protocol;
mod rpc;
mod rpc_dispatch;
pub mod servers;
pub mod symbols;

pub use client::LspClient;
pub use config::{LspConfig, ResolvedServer};
pub use pool::LspPool;
pub use servers::ServerConfig;

use thiserror::Error;

/// Typed LSP errors; [`Display`](std::fmt::Display) is model-facing copy.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LspError {
    #[error("{}", no_server_message(extension))]
    NoServer { extension: String },
    #[error("language server `{server}` is disabled in .omnicode/lsp.toml")]
    Disabled { server: String },
    #[error("language server `{command}` is not available: {reason}")]
    Unavailable { command: String, reason: String },
    #[error(
        "could not determine a language server for workspace `{root}`; pass `path` or add a [servers.<id>] entry to .omnicode/lsp.toml"
    )]
    NoWorkspaceServer { root: String },
    #[error("invalid LSP config: {0}")]
    Config(String),
    #[error("LSP I/O error: {0}")]
    Io(String),
    #[error("LSP request `{method}` timed out after {timeout_ms} ms")]
    Timeout { method: String, timeout_ms: u64 },
    #[error("LSP server closed the connection{}", closed_detail(detail))]
    Closed { detail: String },
    #[error("LSP server error {code}: {message}")]
    Rpc { code: i64, message: String },
    #[error("LSP protocol error: {0}")]
    Protocol(String),
    #[error("invalid LSP request: {0}")]
    InvalidRequest(String),
    #[error("LSP request cancelled")]
    Cancelled,
}

impl LspError {
    /// Whether this error means no usable server is available (no extension
    /// match, disabled, missing binary or unresolved workspace server).
    pub fn is_unavailable(&self) -> bool {
        matches!(
            self,
            LspError::NoServer { .. }
                | LspError::Disabled { .. }
                | LspError::Unavailable { .. }
                | LspError::NoWorkspaceServer { .. }
        )
    }

    /// Whether the connection is dead and the pooled client should be evicted.
    pub fn is_closed(&self) -> bool {
        matches!(self, LspError::Closed { .. } | LspError::Protocol(_))
    }
}

fn no_server_message(extension: &str) -> String {
    if extension.trim().is_empty() {
        "no language server is configured for files without an extension; install one of the defaults (rust-analyzer, typescript-language-server, pyright-langserver) or add a [servers.<id>] entry to .omnicode/lsp.toml".to_string()
    } else {
        format!(
            "no language server is configured for .{} files; install one of the defaults (rust-analyzer, typescript-language-server, pyright-langserver) or add a [servers.<id>] entry to .omnicode/lsp.toml",
            extension.trim()
        )
    }
}

fn closed_detail(detail: &str) -> String {
    let detail = detail.trim();
    if detail.is_empty() {
        String::new()
    } else {
        format!(" ({detail})")
    }
}

/// Model-facing result of one LSP operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspOutput {
    pub text: String,
    /// Server id from configuration (`rust`, `typescript`, `python`, …).
    pub server: String,
    /// LSP languageId used for the document/workspace.
    pub language: String,
    /// Number of diagnostics/locations/symbols found.
    pub count: usize,
    /// True when list output was capped at [`servers::MAX_RESULTS`].
    pub truncated: bool,
}
