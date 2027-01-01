//! `omnicode mcp edit` (spec 0027a): change one server's command/args or
//! remote URL/transport/auth while preserving unrelated fields.

use std::path::Path;

use clap::Args;
use omnicode_sdk::mcp::config::{CommonConfig, RemoteConfig, ServerConfig, StdioConfig};
use omnicode_sdk::mcp::config_file::{load, save};

#[derive(Args, Debug, Clone)]
pub struct McpEditArgs {
    /// New stdio command (switches a remote server to stdio).
    #[arg(long)]
    command: Option<String>,
    /// Argument for the stdio command (repeatable; replaces args).
    #[arg(long = "arg", allow_hyphen_values = true)]
    args: Vec<String>,
    /// New remote endpoint URL (switches a stdio server to HTTP/SSE).
    #[arg(long)]
    url: Option<String>,
    /// Transport: `http` or `sse` for --url, `stdio` for --command.
    #[arg(long)]
    transport: Option<String>,
    /// Environment variable holding a bearer token (remote servers).
    #[arg(long = "bearer-env")]
    bearer_env: Option<String>,
    /// Auth mode (`oauth`) for remote servers.
    #[arg(long)]
    auth: Option<String>,
    /// Allow loopback/private remote endpoints and plain HTTP.
    #[arg(long = "allow-private-network")]
    allow_private_network: bool,
}

fn remote_auth(raw: &str) -> Result<String, String> {
    if raw.eq_ignore_ascii_case("oauth") {
        Ok("oauth".to_string())
    } else {
        Err(format!(
            "unsupported MCP auth '{raw}' (only 'oauth' is supported)"
        ))
    }
}

pub fn edit(home: &Path, name: &str, args: McpEditArgs) -> Result<(), String> {
    if args.command.is_some() && args.url.is_some() {
        return Err("provide either --command or --url, not both".into());
    }
    let any = args.command.is_some()
        || args.url.is_some()
        || !args.args.is_empty()
        || args.transport.is_some()
        || args.bearer_env.is_some()
        || args.auth.is_some()
        || args.allow_private_network;
    if !any {
        return Err(
            "no changes provided; pass --command/--arg/--url/--transport/--bearer-env/--auth/--allow-private-network"
                .into(),
        );
    }
    let mut servers = load(home)?;
    let Some(existing) = servers.get(name).cloned() else {
        return Err(format!("MCP server '{name}' not found"));
    };
    let was_stdio = matches!(&existing, ServerConfig::Stdio(_));
    let was_sse = matches!(&existing, ServerConfig::Sse(_));

    let updated = if let Some(command) = args.command.clone() {
        if let Some(kind) = args.transport.as_deref()
            && kind != "stdio"
        {
            return Err(format!("--command uses stdio transport, got '{kind}'"));
        }
        if args.auth.is_some() || args.bearer_env.is_some() || args.allow_private_network {
            return Err(
                "--auth/--bearer-env/--allow-private-network apply to HTTP/SSE servers".into(),
            );
        }
        let mut stdio = match existing {
            ServerConfig::Stdio(stdio) => stdio,
            _ => StdioConfig {
                command: String::new(),
                args: Vec::new(),
                env: Default::default(),
                inherit_env: None,
                cwd: None,
                allow_workspace_command: None,
                common: CommonConfig::default(),
            },
        };
        if !was_stdio || !args.args.is_empty() {
            stdio.args = args.args.clone();
        }
        stdio.command = command;
        ServerConfig::Stdio(stdio)
    } else if let Some(url) = args.url.clone() {
        if !args.args.is_empty() {
            return Err("--arg applies to stdio servers".into());
        }
        let kind = args.transport.clone().unwrap_or_else(|| {
            if was_sse {
                "sse".to_string()
            } else {
                "http".to_string()
            }
        });
        if kind != "http" && kind != "sse" {
            return Err(format!(
                "--url transport must be 'http' or 'sse', got '{kind}'"
            ));
        }
        let mut remote = match existing {
            ServerConfig::Http(remote) | ServerConfig::Sse(remote) => remote,
            _ => RemoteConfig {
                url: String::new(),
                headers: Default::default(),
                auth: None,
                bearer_token_env_var: None,
                allow_private_network: None,
                common: CommonConfig::default(),
            },
        };
        remote.url = url;
        if let Some(auth) = args.auth.as_deref() {
            remote.auth = Some(remote_auth(auth)?);
        }
        if let Some(env) = args.bearer_env.clone() {
            remote.bearer_token_env_var = Some(env);
        }
        if args.allow_private_network {
            remote.allow_private_network = Some(true);
        }
        if kind == "sse" {
            ServerConfig::Sse(remote)
        } else {
            ServerConfig::Http(remote)
        }
    } else {
        match existing {
            ServerConfig::Stdio(mut stdio) => {
                if args.transport.is_some()
                    || args.auth.is_some()
                    || args.bearer_env.is_some()
                    || args.allow_private_network
                {
                    return Err(
                        "--transport/--auth/--bearer-env/--allow-private-network need --url for stdio servers"
                            .into(),
                    );
                }
                stdio.args = args.args.clone();
                ServerConfig::Stdio(stdio)
            }
            ServerConfig::Http(mut remote) | ServerConfig::Sse(mut remote) => {
                if !args.args.is_empty() {
                    return Err("--arg applies to stdio servers".into());
                }
                if let Some(auth) = args.auth.as_deref() {
                    remote.auth = Some(remote_auth(auth)?);
                }
                if let Some(env) = args.bearer_env.clone() {
                    remote.bearer_token_env_var = Some(env);
                }
                if args.allow_private_network {
                    remote.allow_private_network = Some(true);
                }
                if let Some(kind) = args.transport.as_deref() {
                    match kind {
                        "http" => ServerConfig::Http(remote),
                        "sse" => ServerConfig::Sse(remote),
                        other => {
                            return Err(format!(
                                "transport must be 'http' or 'sse', got '{other}'"
                            ));
                        }
                    }
                } else if was_sse {
                    ServerConfig::Sse(remote)
                } else {
                    ServerConfig::Http(remote)
                }
            }
        }
    };

    servers.insert(name.to_string(), updated);
    save(home, &servers)?;
    println!("Updated MCP server \"{name}\".");
    Ok(())
}
