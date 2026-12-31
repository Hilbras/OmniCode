//! SDK LSP wiring (spec 0021g): the default per-session stdio `LspPool`
//! wrapped in the object-safe `LspPort` used by the `Lsp` tool.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use omnicode_lsp::{LspError, LspOutput, LspPool};
use omnicode_tools::{LspOperation, LspPort, LspRequest, LspResult};

/// Default host LSP port for a session rooted at `workspace` (lazy pool).
/// Project `.omnicode/lsp.toml` server overrides load only when `trusted`.
pub fn lsp_port_for(workspace: &Path, trusted: bool) -> Arc<dyn LspPort> {
    Arc::new(SessionLspPort {
        pool: Arc::new(LspPool::new_trusted(workspace, trusted)),
    })
}

/// Use the host-supplied LSP port override when present, else the default pool.
pub fn port_for(options: &crate::harness::HarnessOptions) -> Arc<dyn LspPort> {
    options
        .lsp_port
        .clone()
        .unwrap_or_else(|| lsp_port_for(&options.cwd, options.trusted))
}

impl crate::session::SessionHandle {
    /// Host LSP port for this session (default: stdio client pool rooted at cwd).
    pub fn lsp_port(&self) -> Arc<dyn LspPort> {
        self.lsp_port.clone()
    }
}

/// `LspPort` backed by a shared [`LspPool`].
pub struct SessionLspPort {
    pool: Arc<LspPool>,
}

impl SessionLspPort {
    pub fn new(pool: Arc<LspPool>) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &Arc<LspPool> {
        &self.pool
    }
}

fn require_path(request: &LspRequest) -> Result<&Path, LspError> {
    request
        .path
        .as_deref()
        .map(Path::new)
        .ok_or_else(|| LspError::InvalidRequest("path is required for this operation".into()))
}

fn require_position(request: &LspRequest) -> Result<(u32, u32), LspError> {
    let line = request
        .line
        .ok_or_else(|| LspError::InvalidRequest("line is required for this operation".into()))?;
    let character = request.character.ok_or_else(|| {
        LspError::InvalidRequest("character is required for this operation".into())
    })?;
    Ok((line, character))
}

fn dispatch(pool: &LspPool, request: &LspRequest) -> Result<LspResult, LspError> {
    let timeout = request.timeout_ms;
    let output: LspOutput = match request.operation {
        LspOperation::Diagnostics => pool.diagnostics(require_path(request)?, timeout)?,
        LspOperation::Hover => {
            let (line, character) = require_position(request)?;
            pool.hover(require_path(request)?, line, character, timeout)?
        }
        LspOperation::Definition => {
            let (line, character) = require_position(request)?;
            pool.definition(require_path(request)?, line, character, timeout)?
        }
        LspOperation::References => {
            let (line, character) = require_position(request)?;
            pool.references(require_path(request)?, line, character, timeout)?
        }
        LspOperation::DocumentSymbols => pool.document_symbols(require_path(request)?, timeout)?,
        LspOperation::WorkspaceSymbols => pool.workspace_symbols(
            request.query.as_deref().unwrap_or(""),
            request.path.as_deref().map(Path::new),
            timeout,
        )?,
    };
    Ok(LspResult {
        text: output.text,
        server: output.server,
        language: output.language,
        count: output.count,
        truncated: output.truncated,
    })
}

#[async_trait]
impl LspPort for SessionLspPort {
    async fn request(&self, request: LspRequest) -> Result<LspResult, String> {
        let pool = self.pool.clone();
        tokio::task::spawn_blocking(move || dispatch(&pool, &request))
            .await
            .map_err(|error| format!("LSP worker failed: {error}"))?
            .map_err(|error| error.to_string())
    }

    async fn shutdown(&self) {
        let pool = self.pool.clone();
        let _ = tokio::task::spawn_blocking(move || pool.shutdown()).await;
    }
}

/// Build a port around a caller-owned pool (tests/embedders).
pub fn port_with_pool(pool: Arc<LspPool>) -> Arc<dyn LspPort> {
    Arc::new(SessionLspPort::new(pool))
}

/// Workspace root used by the default session LSP pool.
pub fn workspace_root_for(workspace: &Path) -> PathBuf {
    workspace.to_path_buf()
}
