//! Per-workspace LSP client pool: lazy server startup, one client per
//! (server id, root), graceful shutdown and typed unavailable errors.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Value, json};

use crate::client::LspClient;
use crate::config::{LspConfig, ResolvedServer};
use crate::format::{self, Rendered};
use crate::servers::clamp_timeout;
use crate::symbols;
use crate::{LspError, LspOutput};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ClientKey {
    server_id: String,
    root: PathBuf,
}

pub struct LspPool {
    workspace_root: PathBuf,
    trusted: bool,
    config: Mutex<Option<LspConfig>>,
    clients: Mutex<HashMap<ClientKey, Arc<LspClient>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

impl LspPool {
    /// Create a pool for `workspace_root`; `.omnicode/lsp.toml` is loaded
    /// lazily on first use.
    pub fn new(workspace_root: impl Into<PathBuf>) -> Self {
        Self::new_trusted(workspace_root, true)
    }

    /// Create a pool for `workspace_root`; project `.omnicode/lsp.toml` server
    /// overrides (command/args/env) load only when `trusted`. An untrusted
    /// workspace uses the built-in server defaults.
    pub fn new_trusted(workspace_root: impl Into<PathBuf>, trusted: bool) -> Self {
        Self {
            workspace_root: absolute(&workspace_root.into()),
            trusted,
            config: Mutex::new(None),
            clients: Mutex::new(HashMap::new()),
        }
    }

    /// Create a pool with an explicit configuration (tests/embedders).
    pub fn with_config(workspace_root: impl Into<PathBuf>, config: LspConfig) -> Self {
        Self {
            workspace_root: absolute(&workspace_root.into()),
            trusted: true,
            config: Mutex::new(Some(config)),
            clients: Mutex::new(HashMap::new()),
        }
    }

    pub fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    fn config(&self) -> Result<LspConfig, LspError> {
        if let Some(config) = lock(&self.config).clone() {
            return Ok(config);
        }
        let config = if self.trusted {
            LspConfig::load(&self.workspace_root)?
        } else {
            LspConfig::default()
        };
        *lock(&self.config) = Some(config.clone());
        Ok(config)
    }

    fn client_for(
        &self,
        resolved: &ResolvedServer,
        config: &LspConfig,
    ) -> Result<Arc<LspClient>, LspError> {
        let key = ClientKey {
            server_id: resolved.server.id.clone(),
            root: resolved.root.clone(),
        };
        if let Some(client) = lock(&self.clients).get(&key).cloned() {
            return Ok(client);
        }
        let client = LspClient::start(
            &resolved.server,
            &resolved.root,
            Duration::from_millis(config.initialize_timeout_ms),
        )?;
        let mut clients = lock(&self.clients);
        if let Some(existing) = clients.get(&key).cloned() {
            return Ok(existing);
        }
        clients.insert(key, client.clone());
        Ok(client)
    }

    fn remove_client(&self, resolved: &ResolvedServer, client: &Arc<LspClient>) {
        let key = ClientKey {
            server_id: resolved.server.id.clone(),
            root: resolved.root.clone(),
        };
        let mut clients = lock(&self.clients);
        if clients
            .get(&key)
            .is_some_and(|existing| Arc::ptr_eq(existing, client))
        {
            clients.remove(&key);
        }
    }

    fn with_client<T>(
        &self,
        resolved: &ResolvedServer,
        config: &LspConfig,
        operation: impl FnOnce(&LspClient) -> Result<T, LspError>,
    ) -> Result<T, LspError> {
        let client = self.client_for(resolved, config)?;
        let result = operation(&client);
        if let Err(error) = &result
            && error.is_closed()
        {
            self.remove_client(resolved, &client);
        }
        result
    }

    fn timeout(config: &LspConfig, timeout_ms: Option<u64>) -> Duration {
        Duration::from_millis(clamp_timeout(
            timeout_ms.unwrap_or(config.request_timeout_ms),
        ))
    }

    fn output(resolved: &ResolvedServer, rendered: Rendered) -> LspOutput {
        LspOutput {
            text: rendered.text,
            server: resolved.server.id.clone(),
            language: resolved.language_id.clone(),
            count: rendered.count,
            truncated: rendered.truncated,
        }
    }

    /// `diagnostics`: sync the document and return published diagnostics.
    pub fn diagnostics(&self, path: &Path, timeout_ms: Option<u64>) -> Result<LspOutput, LspError> {
        let config = self.config()?;
        let resolved = config.resolve_for_path(path, &self.workspace_root)?;
        let timeout = Self::timeout(&config, timeout_ms);
        let wait_ms = config
            .diagnostics_timeout_ms
            .min(timeout.as_millis() as u64);
        let diagnostics = self.with_client(&resolved, &config, |client| {
            client.diagnostics(path, Duration::from_millis(wait_ms))
        })?;
        let rendered = format::render_diagnostics(path, &self.workspace_root, &diagnostics);
        Ok(Self::output(&resolved, rendered))
    }

    /// `hover` at zero-based LSP position `(line, character)`.
    pub fn hover(
        &self,
        path: &Path,
        line: u32,
        character: u32,
        timeout_ms: Option<u64>,
    ) -> Result<LspOutput, LspError> {
        let config = self.config()?;
        let resolved = config.resolve_for_path(path, &self.workspace_root)?;
        let timeout = Self::timeout(&config, timeout_ms);
        let server = resolved.server.id.clone();
        let rendered = self.with_client(&resolved, &config, |client| {
            let uri = client.ensure_open(path)?;
            let value = client.request(
                "textDocument/hover",
                json!({
                    "textDocument": {"uri": uri},
                    "position": {"line": line, "character": character}
                }),
                timeout,
            )?;
            Ok(format::render_hover(
                path,
                &self.workspace_root,
                u64::from(line) + 1,
                u64::from(character) + 1,
                &server,
                &value,
            ))
        })?;
        Ok(Self::output(&resolved, rendered))
    }

    /// `definition` at zero-based LSP position `(line, character)`.
    pub fn definition(
        &self,
        path: &Path,
        line: u32,
        character: u32,
        timeout_ms: Option<u64>,
    ) -> Result<LspOutput, LspError> {
        let config = self.config()?;
        let resolved = config.resolve_for_path(path, &self.workspace_root)?;
        let timeout = Self::timeout(&config, timeout_ms);
        let rendered = self.with_client(&resolved, &config, |client| {
            let uri = client.ensure_open(path)?;
            let value = client.request(
                "textDocument/definition",
                json!({
                    "textDocument": {"uri": uri},
                    "position": {"line": line, "character": character}
                }),
                timeout,
            )?;
            Ok(format::render_definition(
                path,
                &self.workspace_root,
                u64::from(line) + 1,
                u64::from(character) + 1,
                &value,
            ))
        })?;
        Ok(Self::output(&resolved, rendered))
    }

    /// `references` at zero-based LSP position `(line, character)`.
    pub fn references(
        &self,
        path: &Path,
        line: u32,
        character: u32,
        timeout_ms: Option<u64>,
    ) -> Result<LspOutput, LspError> {
        let config = self.config()?;
        let resolved = config.resolve_for_path(path, &self.workspace_root)?;
        let timeout = Self::timeout(&config, timeout_ms);
        let rendered = self.with_client(&resolved, &config, |client| {
            let uri = client.ensure_open(path)?;
            let value = client.request(
                "textDocument/references",
                json!({
                    "textDocument": {"uri": uri},
                    "position": {"line": line, "character": character},
                    "context": {"includeDeclaration": true}
                }),
                timeout,
            )?;
            Ok(format::render_references(
                path,
                &self.workspace_root,
                u64::from(line) + 1,
                u64::from(character) + 1,
                &value,
            ))
        })?;
        Ok(Self::output(&resolved, rendered))
    }

    /// `document_symbols` for `path`.
    pub fn document_symbols(
        &self,
        path: &Path,
        timeout_ms: Option<u64>,
    ) -> Result<LspOutput, LspError> {
        let config = self.config()?;
        let resolved = config.resolve_for_path(path, &self.workspace_root)?;
        let timeout = Self::timeout(&config, timeout_ms);
        let rendered = self.with_client(&resolved, &config, |client| {
            let uri = client.ensure_open(path)?;
            let value = client.request(
                "textDocument/documentSymbol",
                json!({"textDocument": {"uri": uri}}),
                timeout,
            )?;
            Ok(symbols::render_document_symbols(
                path,
                &self.workspace_root,
                &value,
            ))
        })?;
        Ok(Self::output(&resolved, rendered))
    }

    /// `workspace_symbols`: with `path` selects that file's server/root;
    /// without it picks the first enabled server whose markers exist at the
    /// workspace root.
    pub fn workspace_symbols(
        &self,
        query: &str,
        path: Option<&Path>,
        timeout_ms: Option<u64>,
    ) -> Result<LspOutput, LspError> {
        let config = self.config()?;
        let resolved = match path {
            Some(path) => config.resolve_for_path(path, &self.workspace_root)?,
            None => config.resolve_for_workspace(&self.workspace_root)?,
        };
        let timeout = Self::timeout(&config, timeout_ms);
        let rendered = self.with_client(&resolved, &config, |client| {
            let value: Value =
                client.request("workspace/symbol", json!({"query": query}), timeout)?;
            Ok(symbols::render_workspace_symbols(
                query,
                &self.workspace_root,
                &value,
            ))
        })?;
        Ok(Self::output(&resolved, rendered))
    }

    /// Number of live pooled clients (diagnostics/tests).
    pub fn live_clients(&self) -> usize {
        lock(&self.clients).len()
    }

    /// Gracefully shut down every pooled server and clear the pool.
    pub fn shutdown(&self) {
        let clients: Vec<Arc<LspClient>> = lock(&self.clients).drain().map(|(_, c)| c).collect();
        for client in clients {
            client.shutdown(Duration::from_millis(250));
        }
    }
}

impl Drop for LspPool {
    fn drop(&mut self) {
        self.shutdown();
    }
}
