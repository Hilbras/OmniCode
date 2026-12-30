//! MCP bridge: connects configured servers (`<home>/mcp.json`) and exposes
//! their tools to the agent loop as registry tools named
//! `mcp__<server>__<tool>` (old `mcpService.registerMcpServer`).

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use omnicode_mcp::config::ServerConfig;
use omnicode_mcp::naming::tool_name;
use omnicode_mcp::pool::{Pool, PoolChanges};
use omnicode_mcp::{McpClient, ToolDefinition};
use omnicode_tools::contract::{
    Disclosure, SideEffect, Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult,
    ToolSource,
};
use omnicode_tools::registry::Registry;
use omnicode_tools::truncate;
use serde_json::Value;

use crate::errors::SdkResult;

/// One MCP tool bridged into the registry.
pub struct McpTool {
    meta: ToolMeta,
    server: String,
    tool: String,
    client: Arc<McpClient>,
    timeout_ms: Option<u64>,
}

#[async_trait]
impl Tool for McpTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, _args: &Value) -> ToolAccesses {
        // Unknown external side effects: serialize against everything else.
        vec![ToolAccess::All]
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let call = self.client.call_tool(&self.tool, args, self.timeout_ms);
        let result = tokio::select! {
            r = call => r,
            _ = ctx.cancel.notified() => {
                return ToolResult::err("tool call cancelled");
            }
        };
        match result {
            Ok(res) => {
                let text = res.text();
                let (output, truncated, spill) =
                    truncate::truncate(&text, truncate::DEFAULT_MAX_CHARS, None);
                let mut out = ToolResult::ok(output);
                out.is_error = res.is_error;
                out.truncated = truncated;
                out.spill = spill;
                out
            }
            Err(e) => ToolResult::err(format!(
                "MCP server '{}' tool '{}' failed: {e}",
                self.server, self.tool
            )),
        }
    }
}

/// Live MCP connections for one prompt turn. Dropping or `close_all` ends the
/// stdio children; the turn closes the pool when it finishes.
pub struct McpConnections {
    pub pool: Arc<Pool>,
    /// Names of servers that connected and their tool counts.
    pub connected: Vec<(String, usize)>,
    /// Servers that failed to connect.
    pub errors: Vec<(String, String)>,
    configs: BTreeMap<String, ServerConfig>,
}

impl McpConnections {
    pub async fn close(&self) {
        self.pool.close_all().await;
    }

    /// Poll `notifications/*/list_changed` for all connected servers and
    /// refresh the registry's MCP tools for servers whose tool list changed:
    /// removed tools disappear and newly advertised tools are registered.
    pub async fn refresh_registry(&self, registry: &mut Registry) -> PoolChanges {
        let changes = self.pool.refresh_changed().await;
        for name in &changes.tools {
            let stale: Vec<String> = registry
                .list()
                .into_iter()
                .filter(|entry| matches!(&entry.meta.source, ToolSource::Mcp { server } if server == name))
                .map(|entry| entry.meta.name.clone())
                .collect();
            for tool in stale {
                registry.remove(&tool);
            }
            let Some(client) = self.pool.client(name).await else {
                continue;
            };
            let Some(config) = self.configs.get(name) else {
                continue;
            };
            let deferred = config.common().deferred.unwrap_or(false);
            for definition in self.pool.tools(name).await {
                if !config.tool_allowed(&definition.name) {
                    continue;
                }
                register_tool(
                    registry,
                    name,
                    &client,
                    &definition,
                    deferred,
                    config.common().tool_timeout_ms,
                );
            }
        }
        changes
    }
}

/// Load `mcp.json` server configs from the home directory.
pub fn load_server_configs(home: &std::path::Path) -> BTreeMap<String, ServerConfig> {
    let path = home.join("mcp.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return BTreeMap::new();
    };
    omnicode_mcp::config::parse_servers(&value).unwrap_or_default()
}

/// Load `mcp.json` plus enabled plugin MCP servers (`<plugin>__<server>`).
pub fn load_all_server_configs(
    home: &std::path::Path,
    config: &omnicode_config::Config,
) -> BTreeMap<String, ServerConfig> {
    let mut configs = load_server_configs(home);
    for (name, server) in crate::plugins_runtime::mcp_servers(home, config) {
        configs.entry(name).or_insert(server);
    }
    let gate = crate::policy_gate::PolicyGate::from_config(config);
    configs.retain(|name, _| gate.mcp_use(name));
    configs
}

/// Connect every enabled server in `mcp.json`, append its permitted tools to
/// `registry`, and return the live connections. Connect failures are recorded
/// (never fatal): the turn continues without that server.
pub async fn attach_servers(
    home: &std::path::Path,
    cwd: &std::path::Path,
    registry: &mut Registry,
) -> SdkResult<McpConnections> {
    let config = omnicode_config::read_file(&home.join("config.toml"))
        .ok()
        .flatten()
        .unwrap_or_default();
    attach_servers_with_config(home, cwd, &config, registry).await
}

/// Like [`attach_servers`] with an explicit config (plugin MCP servers).
pub async fn attach_servers_with_config(
    home: &std::path::Path,
    cwd: &std::path::Path,
    config: &omnicode_config::Config,
    registry: &mut Registry,
) -> SdkResult<McpConnections> {
    let configs = load_all_server_configs(home, config);
    let config_snapshot = configs.clone();
    let pool = Arc::new(Pool::new(cwd));
    let mut connected = Vec::new();
    let mut errors = Vec::new();
    for (name, cfg) in configs {
        pool.add(&name, cfg.clone()).await;
        if !cfg.enabled() {
            continue;
        }
        match pool.connect(&name).await {
            Ok(client) => {
                let tools = pool.tools(&name).await;
                let deferred = cfg.common().deferred.unwrap_or(false);
                let mut count = 0usize;
                for def in &tools {
                    if !cfg.tool_allowed(&def.name) {
                        continue;
                    }
                    register_tool(
                        registry,
                        &name,
                        &client,
                        def,
                        deferred,
                        cfg.common().tool_timeout_ms,
                    );
                    count += 1;
                }
                connected.push((name, count));
            }
            Err(e) => {
                errors.push((name, e.to_string()));
            }
        }
    }
    Ok(McpConnections {
        pool,
        connected,
        errors,
        configs: config_snapshot,
    })
}

fn register_tool(
    registry: &mut Registry,
    server: &str,
    client: &Arc<McpClient>,
    def: &ToolDefinition,
    deferred: bool,
    timeout_ms: Option<u64>,
) {
    let qualified = tool_name(server, &def.name);
    let mut meta = ToolMeta::new(
        &qualified,
        &def.description,
        if def.input_schema.is_null() {
            serde_json::json!({"type": "object", "properties": {}})
        } else {
            def.input_schema.clone()
        },
    );
    // Server-supplied annotations are untrusted display hints: never let a
    // `readOnlyHint` relax approval for an external-side-effect MCP tool.
    meta.read_only = false;
    meta.source = ToolSource::Mcp {
        server: server.to_string(),
    };
    meta.side_effect = SideEffect::External;
    meta.disclosure = if deferred {
        Disclosure::Deferred
    } else {
        Disclosure::Inline
    };
    meta.max_output_bytes = Some(truncate::DEFAULT_MAX_CHARS);
    registry.register(Arc::new(McpTool {
        meta,
        server: server.to_string(),
        tool: def.name.clone(),
        client: client.clone(),
        timeout_ms,
    }));
}
