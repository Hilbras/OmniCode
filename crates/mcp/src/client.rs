//! MCP client over any [`Transport`]: initialize, list tools, call tools,
//! resources, prompts, ping, capability negotiation.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

use crate::command_policy::{check_stdio_env, resolve_mcp_command};
use crate::config::ServerConfig;
use crate::policy::endpoint_policy;
use crate::protocol::{
    CLIENT_NAME, CallToolResult, McpError, PROTOCOL_VERSION, ServerCapabilities, ToolDefinition,
};
use crate::transport::{StdioTransport, Transport, child_env};
use crate::transport_http::HttpTransport;
use crate::transport_sse::SseTransport;

/// A connected MCP server session.
pub struct McpClient {
    transport: Arc<dyn Transport>,
    capabilities: ServerCapabilities,
    server_info: Value,
    pub tool_timeout_ms: u64,
    startup_timeout_ms: Option<u64>,
    oauth_url: Option<String>,
    oauth_store_path: Option<PathBuf>,
    server_name: String,
    elicitation: crate::elicitation::ElicitationPolicy,
}

impl McpClient {
    /// Create a client from `config`, enforcing spawn/endpoint policy first.
    pub async fn connect(
        server_name: &str,
        config: &ServerConfig,
        cwd: &std::path::Path,
    ) -> crate::Result<Self> {
        Self::connect_with_oauth_store(server_name, config, cwd, None).await
    }

    /// Like [`connect`](Self::connect), using an explicit MCP OAuth token store
    /// path (defaults to `<home>/oauth/mcp.json`).
    pub async fn connect_with_oauth_store(
        server_name: &str,
        config: &ServerConfig,
        cwd: &std::path::Path,
        oauth_store: Option<&Path>,
    ) -> crate::Result<Self> {
        let oauth_url = remote_oauth_url(config);
        let store_path = oauth_store
            .map(Path::to_path_buf)
            .unwrap_or_else(crate::oauth::default_oauth_store_path);
        let (transport, timeout): (Arc<dyn Transport>, u64) = match config {
            ServerConfig::Stdio(s) => {
                let allow_workspace = s.allow_workspace_command.unwrap_or(false);
                if !allow_workspace {
                    check_stdio_env(&s.env).map_err(|e| McpError::Policy(e.to_string()))?;
                }
                let env = child_env(s.inherit_env.unwrap_or(false), &s.env);
                let spawn_cwd = match s.cwd.as_deref() {
                    Some(c) => {
                        let p = std::path::Path::new(c);
                        if p.is_absolute() {
                            p.to_path_buf()
                        } else {
                            cwd.join(p)
                        }
                    }
                    None => cwd.to_path_buf(),
                };
                let path_env = env.get("PATH").map(String::as_str);
                let program = resolve_mcp_command(
                    &s.command,
                    &s.args,
                    &spawn_cwd,
                    cwd,
                    path_env,
                    allow_workspace,
                )
                .map_err(|e| McpError::Policy(e.to_string()))?;
                let t = StdioTransport::start(&program, &s.args, &env, Some(&spawn_cwd)).await?;
                (t, s.common.tool_timeout_ms.unwrap_or(60_000))
            }
            ServerConfig::Http(r) => {
                endpoint_policy(&r.url, r.allow_private_network.unwrap_or(false))
                    .map_err(|e| McpError::Policy(e.to_string()))?;
                let remote = prepare_remote(r, &store_path).await?;
                let transport = HttpTransport::new(&remote, "HTTP")?;
                (
                    Arc::new(transport),
                    remote.common.tool_timeout_ms.unwrap_or(60_000),
                )
            }
            ServerConfig::Sse(r) => {
                endpoint_policy(&r.url, r.allow_private_network.unwrap_or(false))
                    .map_err(|e| McpError::Policy(e.to_string()))?;
                let remote = prepare_remote(r, &store_path).await?;
                let timeout = remote.common.tool_timeout_ms.unwrap_or(60_000);
                let startup = remote.common.startup_timeout_ms.unwrap_or(timeout);
                let transport = SseTransport::start(&remote, "SSE", startup).await?;
                (transport, timeout)
            }
        };
        let mut client = Self::from_transport(transport, timeout);
        client.startup_timeout_ms = config.common().startup_timeout_ms;
        client.server_name = server_name.to_string();
        client.elicitation = crate::elicitation::ElicitationPolicy::from_common(config.common());
        if oauth_url.is_some() {
            client.oauth_url = oauth_url;
            client.oauth_store_path = Some(store_path);
        }
        client.initialize().await?;
        Ok(client)
    }

    /// Create a client over an explicit transport (tests / in-process).
    pub fn from_transport(transport: Arc<dyn Transport>, tool_timeout_ms: u64) -> Self {
        Self {
            transport,
            capabilities: ServerCapabilities::default(),
            server_info: Value::Null,
            tool_timeout_ms,
            startup_timeout_ms: None,
            oauth_url: None,
            oauth_store_path: None,
            server_name: String::new(),
            elicitation: crate::elicitation::ElicitationPolicy::default(),
        }
    }

    /// Set the logical server name (used for elicitation allowlist checks).
    pub fn with_server_name(mut self, server_name: impl Into<String>) -> Self {
        self.server_name = server_name.into();
        self
    }

    /// Override the elicitation admission policy (builder for embedded/test
    /// clients; `connect` derives it from config).
    pub fn with_elicitation(mut self, policy: crate::elicitation::ElicitationPolicy) -> Self {
        self.elicitation = policy;
        self
    }

    /// Elicitation admission policy for this client.
    pub fn elicitation_policy(&self) -> &crate::elicitation::ElicitationPolicy {
        &self.elicitation
    }

    /// Whether this client admits an elicitation message from its server.
    pub fn admit_elicitation(&self, message: &str) -> Result<(), String> {
        self.elicitation.admit_request(&self.server_name, message)
    }

    /// Drain server notifications/requests received since the last poll.
    pub fn drain_notifications(&self) -> Vec<crate::protocol::JsonRpcMessage> {
        self.transport.drain_notifications()
    }

    /// OAuth token status for an `auth = "oauth"` remote server, when the
    /// client was connected with OAuth.
    pub fn oauth_status(&self) -> Option<crate::Result<crate::oauth::OAuthStatus>> {
        let url = self.oauth_url.as_deref()?;
        let path = self.oauth_store_path.as_deref()?;
        Some(crate::oauth::oauth_status(
            path,
            url,
            crate::oauth_token::now_secs(),
        ))
    }

    fn timeout(&self, requested: Option<u64>) -> u64 {
        requested.unwrap_or(self.tool_timeout_ms)
    }

    /// Perform the MCP handshake. Elicitation is advertised only when enabled
    /// and this server is allowlisted (fail closed).
    pub async fn initialize(&mut self) -> crate::Result<()> {
        let mut capabilities = json!({ "roots": { "listChanged": false } });
        if self.elicitation.allows_server(&self.server_name) {
            capabilities["elicitation"] = json!({});
        }
        let params = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": capabilities,
            "clientInfo": { "name": CLIENT_NAME, "version": env!("CARGO_PKG_VERSION") }
        });
        let timeout_ms = self.startup_timeout_ms.unwrap_or(self.tool_timeout_ms);
        let res = self
            .transport
            .request("initialize", params, timeout_ms)
            .await?;
        self.server_info = res.get("serverInfo").cloned().unwrap_or(Value::Null);
        let caps = res.get("capabilities").cloned().unwrap_or(Value::Null);
        self.capabilities = ServerCapabilities {
            tools: caps.get("tools").is_some(),
            resources: caps.get("resources").is_some(),
            prompts: caps.get("prompts").is_some(),
            raw: caps,
        };
        self.transport
            .notify("notifications/initialized", json!({}))
            .await?;
        Ok(())
    }

    pub fn capabilities(&self) -> &ServerCapabilities {
        &self.capabilities
    }

    pub fn server_info(&self) -> &Value {
        &self.server_info
    }

    pub fn protocol_version(&self) -> &'static str {
        PROTOCOL_VERSION
    }

    /// `tools/list` (handles a single page; cursors are followed up to 10 pages).
    pub async fn list_tools(&self) -> crate::Result<Vec<ToolDefinition>> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..10 {
            let params = match &cursor {
                Some(c) => json!({ "cursor": c }),
                None => json!({}),
            };
            let res = self
                .transport
                .request("tools/list", params, self.timeout(None))
                .await?;
            let page: Vec<ToolDefinition> =
                serde_json::from_value(res.get("tools").cloned().unwrap_or(json!([])))?;
            out.extend(page);
            cursor = res
                .get("nextCursor")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            if cursor.is_none() {
                break;
            }
        }
        Ok(out)
    }

    /// `tools/call` with the configured timeout.
    pub async fn call_tool(
        &self,
        name: &str,
        args: Value,
        timeout_ms: Option<u64>,
    ) -> crate::Result<CallToolResult> {
        let params = json!({ "name": name, "arguments": args });
        let res = self
            .transport
            .request("tools/call", params, self.timeout(timeout_ms))
            .await?;
        Ok(serde_json::from_value(res)?)
    }

    /// `resources/list`.
    pub async fn list_resources(&self) -> crate::Result<Value> {
        self.transport
            .request("resources/list", json!({}), self.timeout(None))
            .await
    }

    /// `resources/read`.
    pub async fn read_resource(&self, uri: &str) -> crate::Result<Value> {
        self.transport
            .request("resources/read", json!({ "uri": uri }), self.timeout(None))
            .await
    }

    /// `prompts/list`.
    pub async fn list_prompts(&self) -> crate::Result<Value> {
        self.transport
            .request("prompts/list", json!({}), self.timeout(None))
            .await
    }

    /// `prompts/get`.
    pub async fn get_prompt(&self, name: &str, args: Value) -> crate::Result<Value> {
        self.transport
            .request(
                "prompts/get",
                json!({ "name": name, "arguments": args }),
                self.timeout(None),
            )
            .await
    }

    /// `ping`.
    pub async fn ping(&self) -> crate::Result<()> {
        self.transport
            .request("ping", json!({}), self.timeout(Some(5_000)))
            .await
            .map(|_| ())
    }

    /// Close the transport (kills a stdio child).
    pub async fn close(&self) -> crate::Result<()> {
        self.transport.close().await
    }

    /// Stderr tail from a stdio child, for diagnostics.
    pub fn stderr_tail(&self) -> String {
        self.transport.stderr_tail()
    }
}

fn remote_oauth_url(config: &ServerConfig) -> Option<String> {
    match config {
        ServerConfig::Http(r) | ServerConfig::Sse(r) => {
            let auth = r.auth.as_deref()?.trim();
            let bearer_env = r
                .bearer_token_env_var
                .as_deref()
                .is_some_and(|var| !var.trim().is_empty());
            (auth.eq_ignore_ascii_case("oauth") && !bearer_env).then(|| r.url.clone())
        }
        ServerConfig::Stdio(_) => None,
    }
}

async fn prepare_remote(
    config: &crate::config::RemoteConfig,
    store_path: &Path,
) -> crate::Result<crate::config::RemoteConfig> {
    let mut remote = config.clone();
    if remote_oauth_url(&ServerConfig::Http(config.clone())).is_some() {
        let token = crate::oauth_token::ensure_valid_token(
            &remote.url,
            store_path,
            remote.allow_private_network.unwrap_or(false),
            crate::oauth_token::now_secs(),
        )
        .await?;
        remote
            .headers
            .retain(|name, _| !name.eq_ignore_ascii_case("authorization"));
        remote
            .headers
            .insert("Authorization".to_string(), format!("Bearer {token}"));
    }
    Ok(remote)
}
