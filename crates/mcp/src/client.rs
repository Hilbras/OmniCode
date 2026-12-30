//! MCP client over any [`Transport`]: initialize, list tools, call tools,
//! resources, prompts, ping, capability negotiation.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::command_policy::resolve_mcp_command;
use crate::config::ServerConfig;
use crate::policy::endpoint_policy;
use crate::protocol::{
    CLIENT_NAME, CallToolResult, McpError, PROTOCOL_VERSION, ServerCapabilities, ToolDefinition,
};
use crate::transport::{StdioTransport, Transport, child_env};
use crate::transport_http::HttpTransport;

/// A connected MCP server session.
pub struct McpClient {
    transport: Arc<dyn Transport>,
    capabilities: ServerCapabilities,
    server_info: Value,
    pub tool_timeout_ms: u64,
    startup_timeout_ms: Option<u64>,
}

impl McpClient {
    /// Create a client from `config`, enforcing spawn/endpoint policy first.
    pub async fn connect(
        server_name: &str,
        config: &ServerConfig,
        cwd: &std::path::Path,
    ) -> crate::Result<Self> {
        let (transport, timeout): (Arc<dyn Transport>, u64) = match config {
            ServerConfig::Stdio(s) => {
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
                    s.allow_workspace_command.unwrap_or(false),
                )
                .map_err(|e| McpError::Policy(e.to_string()))?;
                let t = StdioTransport::start(&program, &s.args, &env, Some(&spawn_cwd)).await?;
                (t, s.common.tool_timeout_ms.unwrap_or(60_000))
            }
            ServerConfig::Http(r) => {
                endpoint_policy(&r.url, r.allow_private_network.unwrap_or(false))
                    .map_err(|e| McpError::Policy(e.to_string()))?;
                let transport = HttpTransport::new(r, "HTTP")?;
                (
                    Arc::new(transport),
                    r.common.tool_timeout_ms.unwrap_or(60_000),
                )
            }
            ServerConfig::Sse(r) => {
                endpoint_policy(&r.url, r.allow_private_network.unwrap_or(false))
                    .map_err(|e| McpError::Policy(e.to_string()))?;
                return Err(McpError::Protocol(format!(
                    "legacy SSE transport for '{server_name}' is not wired in this pass ({}); use HTTP, in-process or stdio",
                    r.url
                )));
            }
        };
        let mut client = Self::from_transport(transport, timeout);
        client.startup_timeout_ms = config.common().startup_timeout_ms;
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
        }
    }

    fn timeout(&self, requested: Option<u64>) -> u64 {
        requested.unwrap_or(self.tool_timeout_ms)
    }

    /// Perform the MCP handshake.
    pub async fn initialize(&mut self) -> crate::Result<()> {
        let params = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "roots": { "listChanged": false }, "elicitation": {} },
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
