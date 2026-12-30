//! Blocking `/mcp` actions: real connection test/ping and background OAuth
//! login trigger (spec 0030c).

use std::path::Path;
use std::time::Duration;

use omnicode_sdk::mcp::McpClient;
use omnicode_sdk::mcp::config::ServerConfig;
use omnicode_sdk::mcp::oauth_flow::{OAuthOptions, begin_login, open_in_browser};

fn runtime_block_on<F: std::future::Future + Send>(future: F) -> F::Output
where
    F::Output: Send,
{
    omnicode_sdk::runtime::block_on(future)
}

fn remote_url(config: &ServerConfig) -> Option<(&str, bool)> {
    match config {
        ServerConfig::Http(remote) | ServerConfig::Sse(remote) => Some((
            remote.url.as_str(),
            remote.allow_private_network.unwrap_or(false),
        )),
        ServerConfig::Stdio(_) => None,
    }
}

fn remote_oauth(config: &ServerConfig) -> bool {
    match config {
        ServerConfig::Http(remote) | ServerConfig::Sse(remote) => {
            let oauth = remote
                .auth
                .as_deref()
                .is_some_and(|auth| auth.trim().eq_ignore_ascii_case("oauth"));
            let bearer_env = remote
                .bearer_token_env_var
                .as_deref()
                .is_some_and(|var| !var.trim().is_empty());
            oauth && !bearer_env
        }
        ServerConfig::Stdio(_) => false,
    }
}

pub fn is_oauth_server(config: &ServerConfig) -> bool {
    remote_oauth(config)
}

fn display_available() -> bool {
    if std::env::var("OMNICODE_NO_BROWSER")
        .ok()
        .is_some_and(|value| value.trim() == "1")
    {
        return false;
    }
    cfg!(target_os = "macos")
        || std::env::var_os("DISPLAY").is_some()
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// Connect, list tools and ping; report tool count and OAuth token state.
pub fn test_connection(name: &str, config: &ServerConfig, cwd: &Path, home: &Path) -> String {
    let store = home.join("oauth").join("mcp.json");
    let result = runtime_block_on(async {
        let client =
            McpClient::connect_with_oauth_store(name, config, cwd, Some(store.as_path())).await?;
        let tools = client.list_tools().await?;
        client.ping().await?;
        let auth = client
            .oauth_status()
            .map(|status| match status {
                Ok(state) if state.has_tokens && !state.expired => "OAuth: token valid".to_string(),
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
            format!("Connected to \"{name}\": {count} tool(s), ping ok.")
        }
        Ok((count, auth)) => {
            format!("Connected to \"{name}\": {count} tool(s), ping ok ({auth}).")
        }
        Err(error) => format!("Connection to \"{name}\" failed: {error}"),
    }
}

/// Start an OAuth login in a background thread. Returns promptly with the
/// authorization URL (or an error); the detached thread waits for the loopback
/// callback and persists the token on success.
pub fn start_oauth_login(name: &str, config: &ServerConfig, home: &Path) -> String {
    if !remote_oauth(config) {
        return format!("\"{name}\" is not configured for OAuth.");
    }
    let Some((url, allow_private)) = remote_url(config) else {
        return format!("\"{name}\" uses stdio and has no OAuth login.");
    };
    let store_path = home.join("oauth").join("mcp.json");
    let server_url = url.to_string();
    let (sender, receiver) = std::sync::mpsc::channel::<String>();
    let notify = sender.clone();
    std::thread::spawn(move || {
        let result = runtime_block_on(async move {
            let options = OAuthOptions {
                store_path,
                allow_private_network: allow_private,
                open_browser: false,
                timeout_ms: 300_000,
            };
            let pending = begin_login(&server_url, options).await?;
            let auth_url = pending.authorization_url().to_string();
            let _ = notify.send(auth_url);
            pending.wait(300_000).await
        });
        if let Err(error) = result {
            let _ = sender.send(format!("ERROR:{error}"));
        }
    });
    match receiver.recv_timeout(Duration::from_secs(15)) {
        Ok(line) if line.starts_with("ERROR:") => {
            format!("OAuth login failed for \"{name}\": {}", &line[6..])
        }
        Ok(auth_url) => {
            if display_available() {
                let _ = open_in_browser(&auth_url);
            }
            format!("OAuth login for \"{name}\": open {auth_url}")
        }
        Err(_) => format!("OAuth login for \"{name}\" timed out starting."),
    }
}
