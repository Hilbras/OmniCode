//! MCP server configuration (`mcp.json` shape, merged from the corpus).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Common knobs shared by every transport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CommonConfig {
    pub enabled: Option<bool>,
    pub deferred: Option<bool>,
    #[serde(alias = "startupTimeoutMs")]
    pub startup_timeout_ms: Option<u64>,
    #[serde(alias = "toolTimeoutMs")]
    pub tool_timeout_ms: Option<u64>,
    #[serde(alias = "enabledTools")]
    pub enabled_tools: Option<Vec<String>>,
    #[serde(alias = "disabledTools")]
    pub disabled_tools: Option<Vec<String>>,
    #[serde(alias = "alwaysLoad")]
    pub always_load: Option<bool>,
    /// Server-initiated elicitation is disabled unless explicitly enabled and
    /// the server is in `elicitation_allowlist` (fail closed).
    #[serde(default)]
    pub elicitation: Option<bool>,
    #[serde(default, alias = "elicitationAllowlist")]
    pub elicitation_allowlist: Option<Vec<String>>,
}

/// Stdio transport config.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StdioConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default, alias = "inheritEnv")]
    pub inherit_env: Option<bool>,
    pub cwd: Option<String>,
    #[serde(default, alias = "allowWorkspaceCommand")]
    pub allow_workspace_command: Option<bool>,
    #[serde(flatten)]
    pub common: CommonConfig,
}

/// Streamable HTTP / SSE transport config.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteConfig {
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// `"oauth"` enables the OAuth token store.
    pub auth: Option<String>,
    #[serde(alias = "bearerTokenEnvVar")]
    pub bearer_token_env_var: Option<String>,
    #[serde(default, alias = "allowPrivateNetwork")]
    pub allow_private_network: Option<bool>,
    #[serde(flatten)]
    pub common: CommonConfig,
}

/// Discriminated union; `parse` accepts the legacy shorthand forms too.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ServerConfigParse {
    Explicit(ExplicitConfig),
    Shorthand(ShorthandConfig),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "transport", rename_all = "lowercase")]
pub enum ExplicitConfig {
    Stdio(StdioConfig),
    Http(RemoteConfig),
    Sse(RemoteConfig),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShorthandConfig {
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub url: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

/// Normalized server config.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerConfig {
    Stdio(StdioConfig),
    Http(RemoteConfig),
    Sse(RemoteConfig),
}

impl ServerConfig {
    /// Parse one server entry from JSON (`transport` explicit or shorthand).
    pub fn parse(value: &Value) -> std::result::Result<Self, String> {
        if let Some(t) = value.get("transport").and_then(|v| v.as_str()) {
            return match t {
                "stdio" => serde_json::from_value(value.clone())
                    .map(ServerConfig::Stdio)
                    .map_err(|e| e.to_string()),
                "http" => serde_json::from_value(value.clone())
                    .map(ServerConfig::Http)
                    .map_err(|e| e.to_string()),
                "sse" => serde_json::from_value(value.clone())
                    .map(ServerConfig::Sse)
                    .map_err(|e| e.to_string()),
                other => Err(format!("unknown transport '{other}'")),
            };
        }
        if value.get("command").and_then(|v| v.as_str()).is_some() {
            let parsed: StdioConfig =
                serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
            return Ok(ServerConfig::Stdio(parsed));
        }
        if value.get("url").and_then(|v| v.as_str()).is_some() {
            let parsed: RemoteConfig =
                serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
            return Ok(ServerConfig::Http(parsed));
        }
        Err("server config needs either 'command' (stdio) or 'url' (http/sse)".into())
    }

    /// Serialize back to the `mcp.json` JSON shape (round-trips `parse`).
    pub fn to_json(&self) -> Value {
        match self {
            ServerConfig::Stdio(c) => {
                let mut v = serde_json::to_value(c).unwrap_or(Value::Null);
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("transport".into(), Value::String("stdio".into()));
                }
                v
            }
            ServerConfig::Http(c) => {
                let mut v = serde_json::to_value(c).unwrap_or(Value::Null);
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("transport".into(), Value::String("http".into()));
                }
                v
            }
            ServerConfig::Sse(c) => {
                let mut v = serde_json::to_value(c).unwrap_or(Value::Null);
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("transport".into(), Value::String("sse".into()));
                }
                v
            }
        }
    }

    pub fn common(&self) -> &CommonConfig {
        match self {
            ServerConfig::Stdio(c) => &c.common,
            ServerConfig::Http(c) | ServerConfig::Sse(c) => &c.common,
        }
    }

    pub fn enabled(&self) -> bool {
        self.common().enabled.unwrap_or(true)
    }

    /// Whether `tool` is allowed by `enabled_tools`/`disabled_tools`.
    pub fn tool_allowed(&self, tool: &str) -> bool {
        let c = self.common();
        if c.disabled_tools
            .as_ref()
            .is_some_and(|dis| dis.iter().any(|t| t == tool || t == "*"))
        {
            return false;
        }
        if let Some(en) = &c.enabled_tools {
            return en.iter().any(|t| t == tool || t == "*");
        }
        true
    }
}

/// Parse a whole `mcp.json` document (`{"mcpServers": {...}}` or bare map).
pub fn parse_servers(value: &Value) -> std::result::Result<BTreeMap<String, ServerConfig>, String> {
    let map = value
        .get("mcpServers")
        .and_then(|v| v.as_object())
        .or_else(|| value.as_object())
        .ok_or_else(|| "mcp config must be an object".to_string())?;
    let mut out = BTreeMap::new();
    for (name, cfg) in map {
        if name == "mcpServers" {
            continue;
        }
        out.insert(name.clone(), ServerConfig::parse(cfg)?);
    }
    Ok(out)
}
