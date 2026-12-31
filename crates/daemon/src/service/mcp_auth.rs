//! MCP connectivity test and OAuth login (spec 0025d R40): the test runs the
//! same connection a session would use; a login starts the loopback flow and
//! waits for the browser callback in the background.

use std::path::Path;
use std::time::{Duration, Instant};

use omnicode_sdk::mcp::McpClient;
use omnicode_sdk::mcp::config::{RemoteConfig, ServerConfig};
use omnicode_sdk::mcp::config_file::load;
use omnicode_sdk::mcp::oauth_flow::{OAuthOptions, begin_login};
use omnicode_sdk::mcp::oauth_token::revoke_oauth_token;
use serde_json::{Value, json};

use super::mcp::{
    io, is_pending, mark_pending, not_found, oauth_store, oauth_view, remote, unmark_pending,
};
use super::providers::invalid;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{McpAuthStart, McpAuthStatus, McpTestResult};

const TEST_TIMEOUT: Duration = Duration::from_secs(20);
const LOGIN_TIMEOUT_MS: u64 = 5 * 60 * 1000;

async fn probe(
    home: &Path,
    cwd: &Path,
    name: &str,
    config: &ServerConfig,
) -> Result<(Vec<Value>, Option<Value>), String> {
    let client = McpClient::connect_with_oauth_store(name, config, cwd, Some(&oauth_store(home)))
        .await
        .map_err(|error| error.to_string())?;
    let tools = client
        .list_tools()
        .await
        .map_err(|error| error.to_string())?
        .iter()
        .filter_map(|tool| serde_json::to_value(tool).ok())
        .collect();
    client.ping().await.map_err(|error| error.to_string())?;
    let oauth = client
        .oauth_status()
        .map(|status| status.map(|status| json!(status)).unwrap_or(Value::Null));
    let _ = client.close().await;
    Ok((tools, oauth))
}

/// Connect with the same parameters a session uses, list tools and ping.
pub async fn test(home: &Path, cwd: &Path, name: &str) -> McpTestResult {
    let started = Instant::now();
    let failed = |error: String| McpTestResult {
        name: name.to_string(),
        ok: false,
        error: Some(error),
        tools: Vec::new(),
        latency_ms: started.elapsed().as_millis() as u64,
        oauth: None,
    };
    let servers = match load(home) {
        Ok(servers) => servers,
        Err(error) => return failed(error),
    };
    let Some(config) = servers.get(name) else {
        return failed(format!("MCP server '{name}' is not configured"));
    };
    let oauth = oauth_view(home, config);
    match tokio::time::timeout(TEST_TIMEOUT, probe(home, cwd, name, config)).await {
        Ok(Ok((tools, oauth))) => McpTestResult {
            name: name.to_string(),
            ok: true,
            error: None,
            tools,
            latency_ms: started.elapsed().as_millis() as u64,
            oauth,
        },
        Ok(Err(error)) => McpTestResult {
            oauth,
            ..failed(error)
        },
        Err(_) => McpTestResult {
            oauth,
            ..failed(format!(
                "MCP server did not answer within {} s",
                TEST_TIMEOUT.as_secs()
            ))
        },
    }
}

fn remote_for_auth(home: &Path, name: &str) -> Result<RemoteConfig, ApiError> {
    let servers = load(home).map_err(io)?;
    let config = servers.get(name).ok_or_else(|| not_found(name))?;
    let remote = remote(config).ok_or_else(|| invalid("only remote servers support OAuth"))?;
    if remote.auth.as_deref() != Some("oauth") {
        return Err(invalid("server is not configured with auth = 'oauth'"));
    }
    Ok(remote.clone())
}

/// Start a login: the caller opens `authorization_url`; the daemon waits for
/// the loopback callback and stores the tokens itself.
pub async fn start_auth(home: &Path, name: &str) -> Result<McpAuthStart, ApiError> {
    let remote = remote_for_auth(home, name)?;
    if is_pending(name) {
        return Err(ApiError::new(
            ApiErrorCode::Conflict,
            format!("a login for MCP server '{name}' is already pending"),
        ));
    }
    let options = OAuthOptions {
        store_path: oauth_store(home),
        allow_private_network: remote.allow_private_network.unwrap_or(false),
        open_browser: false,
        timeout_ms: LOGIN_TIMEOUT_MS,
    };
    let pending = begin_login(&remote.url, options)
        .await
        .map_err(|error| invalid(format!("OAuth login failed to start: {error}")))?;
    let authorization_url = pending.authorization_url().to_string();
    mark_pending(name);
    let waited = name.to_string();
    tokio::spawn(async move {
        let _ = pending.wait(LOGIN_TIMEOUT_MS).await;
        unmark_pending(&waited);
    });
    Ok(McpAuthStart {
        authorization_url,
        expires_in_ms: LOGIN_TIMEOUT_MS,
    })
}

/// Token status of one server.
pub fn auth_status(home: &Path, name: &str) -> Result<McpAuthStatus, ApiError> {
    let servers = load(home).map_err(io)?;
    let config = servers.get(name).ok_or_else(|| not_found(name))?;
    Ok(McpAuthStatus {
        name: name.to_string(),
        configured: remote(config).is_some_and(|remote| remote.auth.as_deref() == Some("oauth")),
        oauth: oauth_view(home, config),
        pending: is_pending(name),
    })
}

/// Revoke the stored tokens of a server.
pub async fn revoke_auth(home: &Path, name: &str) -> Result<McpAuthStatus, ApiError> {
    let remote = remote_for_auth(home, name)?;
    revoke_oauth_token(
        &remote.url,
        &oauth_store(home),
        remote.allow_private_network.unwrap_or(false),
    )
    .await
    .map_err(|error| io(format!("revocation failed: {error}")))?;
    auth_status(home, name)
}
