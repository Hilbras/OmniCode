//! MCP server administration over `<home>/mcp.json` (spec 0025d R40): list,
//! add, update and remove entries. Mutations go through the shared
//! `mcp::config_file` writer; the connectivity test and OAuth live in
//! `mcp_auth.rs`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use omnicode_sdk::mcp::config::{RemoteConfig, ServerConfig};
use omnicode_sdk::mcp::config_file::{load, save};
use omnicode_sdk::mcp::oauth::oauth_status;
use omnicode_sdk::mcp::oauth_token::now_secs;
use serde_json::{Value, json};

use super::providers::invalid;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{McpPatchBody, McpServerBody, McpServerView, McpServersResponse};

/// Servers with a login waiting for the browser callback (process-wide).
static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(super) fn oauth_store(home: &Path) -> PathBuf {
    home.join("oauth").join("mcp.json")
}

pub(super) fn io(error: String) -> ApiError {
    ApiError::new(ApiErrorCode::Internal, error)
}

pub(super) fn not_found(name: &str) -> ApiError {
    ApiError::new(
        ApiErrorCode::NotFound,
        format!("MCP server '{name}' is not configured"),
    )
}

fn conflict(name: &str) -> ApiError {
    ApiError::new(
        ApiErrorCode::Conflict,
        format!("MCP server '{name}' already exists"),
    )
}

pub(super) fn validate_name(name: &str) -> Result<(), ApiError> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_');
    ok.then_some(())
        .ok_or_else(|| invalid("server name must be [A-Za-z0-9._-], at most 64 characters"))
}

fn transport(config: &ServerConfig) -> &'static str {
    match config {
        ServerConfig::Stdio(_) => "stdio",
        ServerConfig::Http(_) => "http",
        ServerConfig::Sse(_) => "sse",
    }
}

pub(super) fn remote(config: &ServerConfig) -> Option<&RemoteConfig> {
    match config {
        ServerConfig::Stdio(_) => None,
        ServerConfig::Http(remote) | ServerConfig::Sse(remote) => Some(remote),
    }
}

fn target(config: &ServerConfig) -> String {
    match config {
        ServerConfig::Stdio(stdio) => std::iter::once(stdio.command.as_str())
            .chain(stdio.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" "),
        ServerConfig::Http(remote) | ServerConfig::Sse(remote) => remote.url.clone(),
    }
}

fn set_enabled(config: &mut ServerConfig, enabled: bool) {
    match config {
        ServerConfig::Stdio(stdio) => stdio.common.enabled = Some(enabled),
        ServerConfig::Http(remote) | ServerConfig::Sse(remote) => {
            remote.common.enabled = Some(enabled);
        }
    }
}

pub(super) fn is_pending(name: &str) -> bool {
    PENDING
        .lock()
        .map(|pending| pending.iter().any(|pending| pending == name))
        .unwrap_or(false)
}

pub(super) fn mark_pending(name: &str) {
    if let Ok(mut pending) = PENDING.lock() {
        pending.push(name.to_string());
    }
}

pub(super) fn unmark_pending(name: &str) {
    if let Ok(mut pending) = PENDING.lock() {
        pending.retain(|pending| pending != name);
    }
}

pub(super) fn oauth_view(home: &Path, config: &ServerConfig) -> Option<Value> {
    let remote = remote(config)?;
    match oauth_status(&oauth_store(home), &remote.url, now_secs()) {
        Ok(status) => serde_json::to_value(status).ok(),
        Err(error) => Some(json!({ "error": error.to_string() })),
    }
}

fn view(home: &Path, name: &str, config: &ServerConfig) -> McpServerView {
    McpServerView {
        name: name.to_string(),
        transport: transport(config).to_string(),
        enabled: config.enabled(),
        target: target(config),
        auth: remote(config).and_then(|remote| remote.auth.clone()),
        oauth: oauth_view(home, config),
        pending: is_pending(name),
    }
}

/// Every configured server with its token status.
pub fn list(home: &Path) -> Result<McpServersResponse, ApiError> {
    let servers = load(home).map_err(io)?;
    Ok(McpServersResponse {
        servers: servers
            .iter()
            .map(|(name, config)| view(home, name, config))
            .collect(),
    })
}

/// Add a server entry in the `mcp.json` shape.
pub fn add(home: &Path, body: &McpServerBody) -> Result<McpServerView, ApiError> {
    validate_name(&body.name)?;
    let config = ServerConfig::parse(&body.config).map_err(invalid)?;
    let mut servers = load(home).map_err(io)?;
    if servers.contains_key(&body.name) {
        return Err(conflict(&body.name));
    }
    servers.insert(body.name.clone(), config.clone());
    save(home, &servers).map_err(io)?;
    Ok(view(home, &body.name, &config))
}

/// Replace the entry and/or flip `enabled`.
pub fn update(home: &Path, name: &str, patch: &McpPatchBody) -> Result<McpServerView, ApiError> {
    let mut servers = load(home).map_err(io)?;
    let config = servers.get_mut(name).ok_or_else(|| not_found(name))?;
    if let Some(value) = &patch.config {
        *config = ServerConfig::parse(value).map_err(invalid)?;
    }
    if let Some(enabled) = patch.enabled {
        set_enabled(config, enabled);
    }
    let updated = config.clone();
    save(home, &servers).map_err(io)?;
    Ok(view(home, name, &updated))
}

/// Remove a server entry.
pub fn remove(home: &Path, name: &str) -> Result<String, ApiError> {
    let mut servers = load(home).map_err(io)?;
    if servers.remove(name).is_none() {
        return Err(not_found(name));
    }
    save(home, &servers).map_err(io)?;
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::mcp_auth::start_auth;
    use super::*;
    use serde_json::json;

    fn stdio(command: &str) -> Value {
        json!({ "command": command, "args": ["--root", "."], "env": { "TOKEN": "t" } })
    }

    #[test]
    fn server_entries_round_trip_through_the_shared_document() {
        let home = tempfile::tempdir().expect("tempdir");
        assert!(list(home.path()).unwrap().servers.is_empty());
        let added = add(
            home.path(),
            &McpServerBody {
                name: "fs".into(),
                config: stdio("fs-server"),
            },
        )
        .expect("add");
        assert_eq!(added.transport, "stdio");
        assert!(added.enabled && added.oauth.is_none() && !added.pending);
        assert_eq!(added.target, "fs-server --root .");
        let error = add(
            home.path(),
            &McpServerBody {
                name: "fs".into(),
                config: stdio("other"),
            },
        )
        .expect_err("duplicate");
        assert_eq!(error.code, ApiErrorCode::Conflict);
        let updated = update(
            home.path(),
            "fs",
            &McpPatchBody {
                enabled: Some(false),
                config: None,
            },
        )
        .expect("disable");
        assert!(!updated.enabled);
        let text = std::fs::read_to_string(home.path().join("mcp.json")).unwrap();
        assert!(text.contains("\"enabled\": false"), "{text}");
        assert_eq!(remove(home.path(), "fs").unwrap(), "fs");
        assert_eq!(
            remove(home.path(), "fs").unwrap_err().code,
            ApiErrorCode::NotFound
        );
    }

    #[tokio::test]
    async fn invalid_entries_and_oauth_on_stdio_are_refused() {
        let home = tempfile::tempdir().expect("tempdir");
        let error = add(
            home.path(),
            &McpServerBody {
                name: "bad name".into(),
                config: stdio("x"),
            },
        )
        .expect_err("name");
        assert_eq!(error.code, ApiErrorCode::InvalidRequest);
        let error = add(
            home.path(),
            &McpServerBody {
                name: "fs".into(),
                config: json!({ "command": 7 }),
            },
        )
        .expect_err("config");
        assert_eq!(error.code, ApiErrorCode::InvalidRequest);
        add(
            home.path(),
            &McpServerBody {
                name: "fs".into(),
                config: stdio("fs-server"),
            },
        )
        .expect("add");
        let error = start_auth(home.path(), "fs").await.expect_err("stdio");
        assert_eq!(error.code, ApiErrorCode::InvalidRequest);
        assert!(!list(home.path()).unwrap().servers.is_empty());
    }
}
