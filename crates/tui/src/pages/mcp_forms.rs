//! MCP form helpers: prefill for edit, build config from fields, enable toggle.

use std::collections::BTreeMap;

use omnicode_sdk::mcp::config::{CommonConfig, ServerConfig, StdioConfig};

use crate::pages::form::{Form, FormField};

const TRANSPORTS: [&str; 3] = ["stdio", "http", "sse"];

pub fn edit_form(name: &str, cfg: &ServerConfig) -> Form {
    match cfg {
        ServerConfig::Stdio(s) => Form::new(
            "Edit MCP server",
            vec![
                FormField::text("Name", name),
                FormField::cycle("Transport", &TRANSPORTS, "stdio"),
                FormField::text("Command", s.command.clone()),
                FormField::text("Arguments", s.args.join(" ")),
            ],
        )
        .submit_on_enter(),
        ServerConfig::Http(r) => Form::new(
            "Edit MCP server",
            vec![
                FormField::text("Name", name),
                FormField::cycle("Transport", &TRANSPORTS, "http"),
                FormField::text("URL", r.url.clone()),
                FormField::text(
                    "Arguments",
                    r.bearer_token_env_var.clone().unwrap_or_default(),
                ),
            ],
        )
        .submit_on_enter(),
        ServerConfig::Sse(r) => Form::new(
            "Edit MCP server",
            vec![
                FormField::text("Name", name),
                FormField::cycle("Transport", &TRANSPORTS, "sse"),
                FormField::text("URL", r.url.clone()),
                FormField::text(
                    "Arguments",
                    r.bearer_token_env_var.clone().unwrap_or_default(),
                ),
            ],
        )
        .submit_on_enter(),
    }
}

pub fn build_config(transport: &str, target: &str, extra: &str) -> ServerConfig {
    let args: Vec<String> = extra.split_whitespace().map(|s| s.to_string()).collect();
    match transport {
        "http" | "sse" => {
            let common = CommonConfig::default();
            let bearer = if extra.trim().is_empty() {
                None
            } else {
                Some(extra.trim().to_string())
            };
            let remote = omnicode_sdk::mcp::config::RemoteConfig {
                url: target.to_string(),
                headers: BTreeMap::new(),
                auth: None,
                bearer_token_env_var: bearer,
                allow_private_network: None,
                common,
            };
            if transport == "sse" {
                ServerConfig::Sse(remote)
            } else {
                ServerConfig::Http(remote)
            }
        }
        _ => ServerConfig::Stdio(StdioConfig {
            command: target.to_string(),
            args,
            env: BTreeMap::new(),
            inherit_env: None,
            cwd: None,
            allow_workspace_command: None,
            common: CommonConfig::default(),
        }),
    }
}

pub fn set_enabled(cfg: &mut ServerConfig, enabled: bool) {
    match cfg {
        ServerConfig::Stdio(s) => s.common.enabled = Some(enabled),
        ServerConfig::Http(r) | ServerConfig::Sse(r) => r.common.enabled = Some(enabled),
    }
}
