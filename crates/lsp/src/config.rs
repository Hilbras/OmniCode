//! LSP configuration: built-in language server defaults, project override file
//! (`.omnicode/lsp.toml`), language-id resolution and workspace root discovery.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::LspError;
use crate::servers::{
    DEFAULT_DIAGNOSTICS_TIMEOUT_MS, DEFAULT_INITIALIZE_TIMEOUT_MS, DEFAULT_REQUEST_TIMEOUT_MS,
    MAX_TIMEOUT_MS, MIN_TIMEOUT_MS, ServerConfig, clamp_timeout, default_servers,
};

/// Project override file relative to the workspace root.
pub const PROJECT_CONFIG_PATH: &str = ".omnicode/lsp.toml";

/// Effective LSP configuration for one workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct LspConfig {
    pub request_timeout_ms: u64,
    pub initialize_timeout_ms: u64,
    pub diagnostics_timeout_ms: u64,
    pub servers: BTreeMap<String, ServerConfig>,
}

impl Default for LspConfig {
    fn default() -> Self {
        let servers = default_servers()
            .into_iter()
            .map(|server| (server.id.clone(), server))
            .collect();
        Self {
            request_timeout_ms: DEFAULT_REQUEST_TIMEOUT_MS,
            initialize_timeout_ms: DEFAULT_INITIALIZE_TIMEOUT_MS,
            diagnostics_timeout_ms: DEFAULT_DIAGNOSTICS_TIMEOUT_MS,
            servers,
        }
    }
}

/// Resolved server request: which server, which workspace root, which language id.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedServer {
    pub server: ServerConfig,
    pub root: PathBuf,
    pub language_id: String,
    pub extension: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LspFileConfig {
    request_timeout_ms: Option<u64>,
    initialize_timeout_ms: Option<u64>,
    diagnostics_timeout_ms: Option<u64>,
    servers: BTreeMap<String, ServerOverride>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ServerOverride {
    command: Option<String>,
    args: Option<Vec<String>>,
    env: Option<BTreeMap<String, String>>,
    extensions: Option<Vec<String>>,
    root_markers: Option<Vec<String>>,
    initialization_options: Option<Value>,
    disabled: Option<bool>,
    language_ids: Option<BTreeMap<String, String>>,
}

impl LspConfig {
    /// Parse a project override file layered over the built-in defaults.
    pub fn from_toml(text: &str) -> Result<Self, LspError> {
        let file: LspFileConfig = toml::from_str(text)
            .map_err(|error| LspError::Config(format!("parse {PROJECT_CONFIG_PATH}: {error}")))?;
        let mut config = Self::default();
        if let Some(value) = file.request_timeout_ms {
            config.request_timeout_ms =
                validate_timeout(value, "request_timeout_ms", MIN_TIMEOUT_MS)?;
        }
        if let Some(value) = file.initialize_timeout_ms {
            config.initialize_timeout_ms =
                validate_timeout(value, "initialize_timeout_ms", MIN_TIMEOUT_MS)?;
        }
        if let Some(value) = file.diagnostics_timeout_ms {
            config.diagnostics_timeout_ms = validate_timeout(value, "diagnostics_timeout_ms", 1)?;
        }
        for (id, over) in file.servers {
            let id = id.trim().to_ascii_lowercase();
            if id.is_empty() {
                return Err(LspError::Config("server key must not be empty".into()));
            }
            match config.servers.get_mut(&id) {
                Some(server) => apply_override(server, over)?,
                None => {
                    let command = over
                        .command
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .ok_or_else(|| {
                            LspError::Config(format!(
                                "server `{id}` in {PROJECT_CONFIG_PATH} needs `command` and `extensions`"
                            ))
                        })?;
                    let mut server = ServerConfig::new(&id, command, &[], &[], &[]);
                    apply_override(&mut server, over)?;
                    if server.extensions.is_empty() {
                        return Err(LspError::Config(format!(
                            "server `{id}` in {PROJECT_CONFIG_PATH} needs `command` and `extensions`"
                        )));
                    }
                    config.servers.insert(id, server);
                }
            }
        }
        Ok(config)
    }

    /// Load `.omnicode/lsp.toml` under `workspace_root` when present.
    pub fn load(workspace_root: &Path) -> Result<Self, LspError> {
        let path = workspace_root.join(PROJECT_CONFIG_PATH);
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::from_toml(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(LspError::Config(format!(
                "read {}: {error}",
                path.display()
            ))),
        }
    }

    /// Resolve the server for `path` (extension match + nearest root marker).
    pub fn resolve_for_path(
        &self,
        path: &Path,
        workspace_root: &Path,
    ) -> Result<ResolvedServer, LspError> {
        let workspace = absolute(workspace_root);
        let file = if path.is_absolute() {
            path.to_path_buf()
        } else {
            workspace.join(path)
        };
        let extension = file
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .unwrap_or_default();
        if extension.is_empty() {
            return Err(LspError::NoServer { extension });
        }
        let mut disabled = None;
        let mut matched = None;
        for server in self.servers.values() {
            if server
                .extensions
                .iter()
                .any(|ext| ext.eq_ignore_ascii_case(&extension))
            {
                if server.disabled {
                    disabled.get_or_insert_with(|| server.id.clone());
                } else {
                    matched = Some(server.clone());
                    break;
                }
            }
        }
        let Some(server) = matched else {
            return match disabled {
                Some(server) => Err(LspError::Disabled { server }),
                None => Err(LspError::NoServer { extension }),
            };
        };
        let root = find_root(&file, &workspace, &server.root_markers);
        let language_id = server.language_id(&extension);
        Ok(ResolvedServer {
            server,
            root,
            language_id,
            extension,
        })
    }

    /// Resolve a server for a workspace-level operation (no file path): first
    /// enabled server whose root markers exist at the workspace root.
    pub fn resolve_for_workspace(&self, workspace_root: &Path) -> Result<ResolvedServer, LspError> {
        let workspace = absolute(workspace_root);
        let mut order: Vec<String> = default_servers().into_iter().map(|s| s.id).collect();
        for id in self.servers.keys() {
            if !order.contains(id) {
                order.push(id.clone());
            }
        }
        for id in order {
            let Some(server) = self.servers.get(&id) else {
                continue;
            };
            if server.disabled {
                continue;
            }
            if server
                .root_markers
                .iter()
                .any(|marker| workspace.join(marker).exists())
            {
                let extension = server.extensions.first().cloned().unwrap_or_default();
                let language_id = server.id.clone();
                return Ok(ResolvedServer {
                    server: server.clone(),
                    root: workspace,
                    language_id,
                    extension,
                });
            }
        }
        Err(LspError::NoWorkspaceServer {
            root: workspace.display().to_string(),
        })
    }
}

fn apply_override(server: &mut ServerConfig, over: ServerOverride) -> Result<(), LspError> {
    if let Some(command) = over.command {
        let command = command.trim().to_string();
        if command.is_empty() {
            return Err(LspError::Config(format!(
                "server `{}` command must not be empty",
                server.id
            )));
        }
        server.command = command;
    }
    if let Some(args) = over.args {
        server.args = args;
    }
    if let Some(env) = over.env {
        server.env = env;
    }
    if let Some(extensions) = over.extensions {
        server.extensions = normalize_items(extensions, true);
    }
    if let Some(markers) = over.root_markers {
        server.root_markers = normalize_items(markers, false);
    }
    if let Some(options) = over.initialization_options {
        server.initialization_options = Some(options);
    }
    if let Some(disabled) = over.disabled {
        server.disabled = disabled;
    }
    if let Some(language_ids) = over.language_ids {
        server.language_ids = language_ids
            .into_iter()
            .map(|(key, value)| (key.trim_start_matches('.').to_ascii_lowercase(), value))
            .collect();
    }
    if server.extensions.is_empty() {
        return Err(LspError::Config(format!(
            "server `{}` must list at least one extension",
            server.id
        )));
    }
    Ok(())
}

fn normalize_items(items: Vec<String>, strip_dot: bool) -> Vec<String> {
    items
        .into_iter()
        .map(|item| item.trim().to_string())
        .map(|item| {
            if strip_dot {
                item.trim_start_matches('.').to_string()
            } else {
                item
            }
        })
        .map(|item| item.to_ascii_lowercase())
        .filter(|item| !item.is_empty())
        .collect()
}

fn validate_timeout(value: u64, name: &str, minimum: u64) -> Result<u64, LspError> {
    if value < minimum || value > MAX_TIMEOUT_MS {
        return Err(LspError::Config(format!(
            "{name} must be between {minimum} and {MAX_TIMEOUT_MS} ms"
        )));
    }
    Ok(clamp_timeout(value))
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

fn find_root(file: &Path, workspace: &Path, markers: &[String]) -> PathBuf {
    let mut dir = file.parent();
    while let Some(current) = dir {
        if !current.starts_with(workspace) {
            break;
        }
        if markers.iter().any(|marker| current.join(marker).exists()) {
            return current.to_path_buf();
        }
        if current == workspace {
            break;
        }
        dir = current.parent();
    }
    workspace.to_path_buf()
}
