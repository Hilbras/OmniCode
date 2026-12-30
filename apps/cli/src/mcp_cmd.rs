//! `omnicode mcp` administration: add/list/remove/test/enable/disable servers
//! in `<home>/mcp.json` (spec 0030c).

use std::collections::BTreeMap;
use std::path::Path;

use clap::Subcommand;
use omnicode_sdk::mcp::McpClient;
use omnicode_sdk::mcp::config::{
    CommonConfig, RemoteConfig, ServerConfig, StdioConfig, parse_servers,
};
use serde_json::{Value, json};

#[derive(Subcommand, Debug, Clone)]
pub enum McpCmd {
    /// List configured MCP servers.
    List,
    /// Add an MCP server (stdio via --command or HTTP/SSE via --url).
    Add {
        /// Server name.
        name: String,
        /// Stdio command to spawn.
        #[arg(long)]
        command: Option<String>,
        /// Argument for the stdio command (repeatable).
        #[arg(long = "arg", allow_hyphen_values = true)]
        args: Vec<String>,
        /// Remote MCP endpoint URL.
        #[arg(long)]
        url: Option<String>,
        /// Transport: `stdio`, `http` (default for --url) or `sse`.
        #[arg(long)]
        transport: Option<String>,
        /// Environment variable holding a bearer token.
        #[arg(long = "bearer-env")]
        bearer_env: Option<String>,
        /// Auth mode (`oauth`).
        #[arg(long)]
        auth: Option<String>,
        /// Allow loopback/private remote endpoints and plain HTTP.
        #[arg(long = "allow-private-network")]
        allow_private_network: bool,
    },
    /// Remove an MCP server.
    Remove {
        /// Server name.
        name: String,
    },
    /// Connect, list tools and ping a configured server.
    Test {
        /// Server name.
        name: String,
    },
    /// Enable an MCP server.
    Enable {
        /// Server name.
        name: String,
    },
    /// Disable an MCP server.
    Disable {
        /// Server name.
        name: String,
    },
}

fn config_path(home: &Path) -> std::path::PathBuf {
    home.join("mcp.json")
}

fn load(home: &Path) -> Result<BTreeMap<String, ServerConfig>, String> {
    let path = config_path(home);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let value: Value =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    parse_servers(&value)
}

fn save(home: &Path, servers: &BTreeMap<String, ServerConfig>) -> Result<(), String> {
    let mut map = serde_json::Map::new();
    for (name, config) in servers {
        map.insert(name.clone(), config.to_json());
    }
    let document = json!({ "mcpServers": map });
    let path = config_path(home);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let text = serde_json::to_vec_pretty(&document).map_err(|error| error.to_string())?;
    std::fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))
}

fn transport_name(config: &ServerConfig) -> &'static str {
    match config {
        ServerConfig::Stdio(_) => "stdio",
        ServerConfig::Http(_) => "http",
        ServerConfig::Sse(_) => "sse",
    }
}

fn target(config: &ServerConfig) -> String {
    match config {
        ServerConfig::Stdio(stdio) => {
            let mut parts = vec![stdio.command.clone()];
            parts.extend(stdio.args.iter().cloned());
            parts.join(" ")
        }
        ServerConfig::Http(remote) | ServerConfig::Sse(remote) => remote.url.clone(),
    }
}

fn auth_summary(config: &ServerConfig) -> &'static str {
    match config {
        ServerConfig::Stdio(_) => "-",
        ServerConfig::Http(remote) | ServerConfig::Sse(remote) => {
            if remote
                .auth
                .as_deref()
                .is_some_and(|auth| auth.trim().eq_ignore_ascii_case("oauth"))
            {
                "oauth"
            } else if remote
                .bearer_token_env_var
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                "bearer-env"
            } else {
                "-"
            }
        }
    }
}

fn set_enabled(config: &mut ServerConfig, enabled: bool) {
    match config {
        ServerConfig::Stdio(stdio) => stdio.common.enabled = Some(enabled),
        ServerConfig::Http(remote) | ServerConfig::Sse(remote) => {
            remote.common.enabled = Some(enabled)
        }
    }
}

fn toggle_enabled(home: &Path, name: &str, enable: bool) -> Result<(), String> {
    let mut servers = load(home)?;
    let Some(config) = servers.get_mut(name) else {
        return Err(format!("MCP server '{name}' not found"));
    };
    set_enabled(config, enable);
    save(home, &servers)?;
    println!(
        "{} MCP server \"{name}\".",
        if enable { "Enabled" } else { "Disabled" }
    );
    Ok(())
}

pub fn run(cmd: McpCmd, home: &Path) -> Result<(), String> {
    match cmd {
        McpCmd::List => {
            let servers = load(home)?;
            if servers.is_empty() {
                println!("No MCP servers configured.");
                return Ok(());
            }
            for (name, config) in servers {
                println!(
                    "{name}\t{}\t{}\t{}\t{}",
                    transport_name(&config),
                    if config.enabled() {
                        "enabled"
                    } else {
                        "disabled"
                    },
                    auth_summary(&config),
                    target(&config)
                );
            }
            Ok(())
        }
        McpCmd::Add {
            name,
            command,
            args,
            url,
            transport,
            bearer_env,
            auth,
            allow_private_network,
        } => {
            let name = name.trim().to_string();
            if name.is_empty() {
                return Err("MCP server name must not be empty".into());
            }
            let mut servers = load(home)?;
            if servers.contains_key(&name) {
                return Err(format!("MCP server '{name}' already exists"));
            }
            let config = match (command, url) {
                (Some(_), Some(_)) => {
                    return Err("provide either --command or --url, not both".into());
                }
                (Some(command), None) => {
                    if let Some(kind) = transport.as_deref()
                        && kind != "stdio"
                    {
                        return Err(format!("--command uses stdio transport, got '{kind}'"));
                    }
                    ServerConfig::Stdio(StdioConfig {
                        command,
                        args,
                        env: Default::default(),
                        inherit_env: None,
                        cwd: None,
                        allow_workspace_command: None,
                        common: CommonConfig::default(),
                    })
                }
                (None, Some(url)) => {
                    let kind = transport.unwrap_or_else(|| "http".to_string());
                    if kind != "http" && kind != "sse" {
                        return Err(format!(
                            "--url transport must be 'http' or 'sse', got '{kind}'"
                        ));
                    }
                    let auth = match auth.as_deref() {
                        None => None,
                        Some(value) if value.eq_ignore_ascii_case("oauth") => {
                            Some("oauth".to_string())
                        }
                        Some(other) => {
                            return Err(format!(
                                "unsupported MCP auth '{other}' (only 'oauth' is supported)"
                            ));
                        }
                    };
                    let remote = RemoteConfig {
                        url,
                        headers: Default::default(),
                        auth,
                        bearer_token_env_var: bearer_env,
                        allow_private_network: allow_private_network.then_some(true),
                        common: CommonConfig::default(),
                    };
                    if kind == "sse" {
                        ServerConfig::Sse(remote)
                    } else {
                        ServerConfig::Http(remote)
                    }
                }
                (None, None) => return Err("provide --command (stdio) or --url (http/sse)".into()),
            };
            servers.insert(name.clone(), config);
            save(home, &servers)?;
            println!("Added MCP server \"{name}\".");
            Ok(())
        }
        McpCmd::Remove { name } => {
            let mut servers = load(home)?;
            if servers.remove(&name).is_none() {
                return Err(format!("MCP server '{name}' not found"));
            }
            save(home, &servers)?;
            println!("Removed MCP server \"{name}\".");
            Ok(())
        }
        McpCmd::Enable { name } => toggle_enabled(home, &name, true),
        McpCmd::Disable { name } => toggle_enabled(home, &name, false),
        McpCmd::Test { name } => {
            let servers = load(home)?;
            let Some(config) = servers.get(&name) else {
                return Err(format!("MCP server '{name}' not found"));
            };
            let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            let store = home.join("oauth").join("mcp.json");
            let result = omnicode_sdk::runtime::block_on(async {
                let client =
                    McpClient::connect_with_oauth_store(&name, config, &cwd, Some(&store)).await?;
                let tools = client.list_tools().await?;
                client.ping().await?;
                let auth = client
                    .oauth_status()
                    .map(|status| match status {
                        Ok(state) if state.has_tokens && !state.expired => {
                            "OAuth: token valid".to_string()
                        }
                        Ok(state) if state.has_tokens => "OAuth: token expired".to_string(),
                        Ok(_) => "OAuth: login required".to_string(),
                        Err(error) => format!("OAuth: {error}"),
                    })
                    .unwrap_or_default();
                let _ = client.close().await;
                Ok::<_, omnicode_sdk::mcp::McpError>((tools.len(), auth))
            });
            match result {
                Ok((count, auth)) if auth.is_empty() => {
                    println!("Connected to MCP server \"{name}\" ({count} tool(s), ping ok).");
                    Ok(())
                }
                Ok((count, auth)) => {
                    println!(
                        "Connected to MCP server \"{name}\" ({count} tool(s), ping ok; {auth})."
                    );
                    Ok(())
                }
                Err(error) => Err(format!("MCP server '{name}' test failed: {error}")),
            }
        }
    }
}
