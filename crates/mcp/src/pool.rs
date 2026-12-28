//! Connection pool: one live client per server name, status tracking, lazy start.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::client::McpClient;
use crate::config::ServerConfig;
use crate::protocol::{McpError, ToolDefinition};

/// Lifecycle state of a configured MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerStatus {
    Connected,
    Disabled,
    Disconnected,
    Failed,
    Untrusted,
}

/// A pooled server entry.
pub struct PooledServer {
    pub name: String,
    pub config: ServerConfig,
    pub client: Option<Arc<McpClient>>,
    pub tools: Vec<ToolDefinition>,
    pub status: ServerStatus,
    pub error: Option<String>,
}

/// Pool of MCP clients keyed by server name.
pub struct Pool {
    servers: Mutex<BTreeMap<String, PooledServer>>,
    cwd: PathBuf,
}

impl Pool {
    pub fn new(cwd: impl Into<PathBuf>) -> Self {
        Self {
            servers: Mutex::new(BTreeMap::new()),
            cwd: cwd.into(),
        }
    }

    /// Register a server config (disabled configs stay non-connected).
    pub async fn add(&self, name: &str, config: ServerConfig) {
        let status = if config.enabled() {
            ServerStatus::Disconnected
        } else {
            ServerStatus::Disabled
        };
        self.servers.lock().await.insert(
            name.to_string(),
            PooledServer {
                name: name.to_string(),
                config,
                client: None,
                tools: Vec::new(),
                status,
                error: None,
            },
        );
    }

    /// Connect (or return the live client) for `name`; discovers its tools.
    pub async fn connect(&self, name: &str) -> crate::Result<Arc<McpClient>> {
        let (config, existing) = {
            let mut servers = self.servers.lock().await;
            let Some(entry) = servers.get_mut(name) else {
                return Err(McpError::Protocol(format!("unknown MCP server '{name}'")));
            };
            if let Some(c) = &entry.client {
                return Ok(c.clone());
            }
            if entry.status == ServerStatus::Disabled {
                return Err(McpError::Protocol(format!(
                    "MCP server '{name}' is disabled"
                )));
            }
            (entry.config.clone(), None::<()>)
        };
        let _ = existing;
        match McpClient::connect(name, &config, &self.cwd).await {
            Ok(client) => {
                let tools = client.list_tools().await.unwrap_or_default();
                let client = Arc::new(client);
                let mut servers = self.servers.lock().await;
                if let Some(entry) = servers.get_mut(name) {
                    entry.client = Some(client.clone());
                    entry.tools = tools;
                    entry.status = ServerStatus::Connected;
                    entry.error = None;
                }
                Ok(client)
            }
            Err(e) => {
                let mut servers = self.servers.lock().await;
                if let Some(entry) = servers.get_mut(name) {
                    entry.status = ServerStatus::Failed;
                    entry.error = Some(e.to_string());
                }
                Err(e)
            }
        }
    }

    /// Tools discovered for a server (after connect).
    pub async fn tools(&self, name: &str) -> Vec<ToolDefinition> {
        self.servers
            .lock()
            .await
            .get(name)
            .map(|s| s.tools.clone())
            .unwrap_or_default()
    }

    /// Current status snapshot for every configured server.
    pub async fn statuses(&self) -> BTreeMap<String, ServerStatus> {
        self.servers
            .lock()
            .await
            .iter()
            .map(|(k, v)| (k.clone(), v.status.clone()))
            .collect()
    }

    /// Last error for a server, if any.
    pub async fn last_error(&self, name: &str) -> Option<String> {
        self.servers
            .lock()
            .await
            .get(name)
            .and_then(|s| s.error.clone())
    }

    /// Close every live client.
    pub async fn close_all(&self) {
        let mut servers = self.servers.lock().await;
        for entry in servers.values_mut() {
            if let Some(c) = entry.client.take() {
                let _ = c.close().await;
            }
            if entry.status == ServerStatus::Connected {
                entry.status = ServerStatus::Disconnected;
            }
        }
    }
}
