//! Auth summary for `/mcp` server rows (spec 0030c): OAuth token state from
//! the MCP OAuth store or `bearer env`/empty for static auth.

use std::path::Path;

use omnicode_sdk::mcp::config::{RemoteConfig, ServerConfig};

fn remote_oauth_enabled(config: &RemoteConfig) -> bool {
    let oauth = config
        .auth
        .as_deref()
        .is_some_and(|auth| auth.trim().eq_ignore_ascii_case("oauth"));
    let bearer_env = config
        .bearer_token_env_var
        .as_deref()
        .is_some_and(|var| !var.trim().is_empty());
    oauth && !bearer_env
}

pub(crate) fn auth_summary(home: &Path, config: &ServerConfig) -> String {
    match config {
        ServerConfig::Stdio(_) => String::new(),
        ServerConfig::Http(remote) | ServerConfig::Sse(remote) => {
            if remote_oauth_enabled(remote) {
                let store = home.join("oauth").join("mcp.json");
                match omnicode_sdk::mcp::oauth::oauth_status(
                    &store,
                    &remote.url,
                    omnicode_sdk::mcp::oauth_token::now_secs(),
                ) {
                    Ok(status) if status.has_tokens && !status.expired => {
                        "oauth: token valid".into()
                    }
                    Ok(status) if status.has_tokens => "oauth: token expired".into(),
                    Ok(_) => "oauth: login required".into(),
                    Err(_) => "oauth: store error".into(),
                }
            } else if remote
                .bearer_token_env_var
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                "bearer env".into()
            } else {
                String::new()
            }
        }
    }
}
