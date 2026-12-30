//! One LSP client: handshake, document sync, diagnostics and request helper
//! over the stdio JSON-RPC transport in `rpc.rs`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Value, json};

use crate::LspError;
use crate::protocol::file_uri;
use crate::rpc::RpcTransport;
use crate::servers::ServerConfig;

struct DocState {
    version: i64,
    text: String,
}

/// Result of syncing a document to the server (`didOpen` / `didChange`).
pub struct SyncState {
    pub uri: String,
    pub changed: bool,
    /// Diagnostic generation just before the sync notification; waiting for
    /// `generation > base_generation` observes a publication caused by it.
    pub base_generation: Option<u64>,
}

pub struct LspClient {
    config: ServerConfig,
    root: PathBuf,
    transport: RpcTransport,
    docs: Mutex<HashMap<String, DocState>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

impl LspClient {
    /// Spawn the configured server and perform the `initialize` /
    /// `initialized` handshake. Returns a typed `Unavailable` error when the
    /// command cannot be spawned or initialization fails.
    pub fn start(
        config: &ServerConfig,
        root: &Path,
        initialize_timeout: Duration,
    ) -> Result<Arc<Self>, LspError> {
        let transport = RpcTransport::spawn(config, root)?;
        let client = Arc::new(Self {
            config: config.clone(),
            root: root.to_path_buf(),
            transport,
            docs: Mutex::new(HashMap::new()),
        });
        if let Err(error) = client.initialize(initialize_timeout) {
            client.transport.kill();
            return Err(error);
        }
        Ok(client)
    }

    pub fn config(&self) -> &ServerConfig {
        &self.config
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn initialize(&self, timeout: Duration) -> Result<(), LspError> {
        let root_uri = file_uri(&self.root);
        let name = self
            .root
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "workspace".to_string());
        let mut params = json!({
            "processId": std::process::id(),
            "clientInfo": {"name": "omnicode", "version": env!("CARGO_PKG_VERSION")},
            "rootUri": root_uri,
            "workspaceFolders": [{"uri": root_uri, "name": name}],
            "capabilities": {
                "textDocument": {
                    "synchronization": {"dynamicRegistration": false, "didSave": true},
                    "hover": {"contentFormat": ["markdown", "plaintext"]},
                    "definition": {"linkSupport": true},
                    "references": {},
                    "documentSymbol": {"hierarchicalDocumentSymbolSupport": true},
                    "publishDiagnostics": {"relatedInformation": true, "versionSupport": true}
                },
                "workspace": {
                    "symbol": {"symbolKind": {"valueSet": (1..=26).collect::<Vec<_>>()}},
                    "workspaceFolders": true,
                    "configuration": true
                }
            }
        });
        if let Some(options) = &self.config.initialization_options {
            params["initializationOptions"] = options.clone();
        }
        let _ = self.transport.request("initialize", params, timeout)?;
        self.transport.notify("initialized", json!({}))
    }

    /// Send a JSON-RPC request and wait up to `timeout`; on timeout send
    /// `$/cancelRequest` for this id and return `LspError::Timeout`.
    pub fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, LspError> {
        self.transport.request(method, params, timeout)
    }

    /// Send a JSON-RPC notification (no response expected).
    pub fn notify(&self, method: &str, params: Value) -> Result<(), LspError> {
        self.transport.notify(method, params)
    }

    /// Open or update a document and notify the server (`didOpen`/`didChange`,
    /// full-text sync).
    pub fn sync_document(&self, path: &Path) -> Result<SyncState, LspError> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| LspError::Io(format!("read {}: {error}", path.display())))?;
        let uri = file_uri(path);
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .unwrap_or_default();
        let language_id = self.config.language_id(&extension);
        let mut docs = lock(&self.docs);
        if let Some(doc) = docs.get_mut(&uri) {
            if doc.text == text {
                return Ok(SyncState {
                    uri,
                    changed: false,
                    base_generation: None,
                });
            }
            let base = self.transport.diagnostic_generation(&uri);
            let version = doc.version + 1;
            self.transport.notify(
                "textDocument/didChange",
                json!({
                    "textDocument": {"uri": uri, "version": version},
                    "contentChanges": [{"text": text}]
                }),
            )?;
            doc.version = version;
            doc.text = text;
            return Ok(SyncState {
                uri,
                changed: true,
                base_generation: Some(base),
            });
        }
        let base = self.transport.diagnostic_generation(&uri);
        self.transport.notify(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": language_id,
                    "version": 1,
                    "text": text
                }
            }),
        )?;
        docs.insert(uri.clone(), DocState { version: 1, text });
        Ok(SyncState {
            uri,
            changed: true,
            base_generation: Some(base),
        })
    }

    /// Ensure `path` is open/synced and return its URI.
    pub fn ensure_open(&self, path: &Path) -> Result<String, LspError> {
        Ok(self.sync_document(path)?.uri)
    }

    /// Sync a document and wait for a `publishDiagnostics` update caused by the
    /// sync (or return the latest report when the document is unchanged).
    pub fn diagnostics(&self, path: &Path, wait_timeout: Duration) -> Result<Vec<Value>, LspError> {
        let sync = self.sync_document(path)?;
        if self.transport.is_closed() {
            return Err(self.transport.closed_error_detail());
        }
        if sync.changed {
            let base = sync.base_generation.unwrap_or(0);
            self.transport
                .wait_diagnostics(&sync.uri, base, wait_timeout)
        } else if self.transport.has_diagnostics(&sync.uri) {
            Ok(self.transport.latest_diagnostics(&sync.uri))
        } else {
            self.transport.wait_diagnostics(&sync.uri, 0, wait_timeout)
        }
    }

    /// Graceful protocol shutdown: `shutdown` request, `exit` notification,
    /// then terminate the child and join its helper threads.
    pub fn shutdown(&self, timeout: Duration) {
        if !self.transport.is_closed() {
            let _ = self.transport.request("shutdown", Value::Null, timeout);
            let _ = self.transport.notify("exit", Value::Null);
            self.transport
                .wait_exit(Duration::from_millis(250).min(timeout));
        }
        self.transport.kill();
    }

    /// Whether the child process is still owned (not yet killed/waited).
    pub fn has_child(&self) -> bool {
        self.transport.has_child()
    }
}
