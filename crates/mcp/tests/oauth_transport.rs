//! Remote transport OAuth wiring (spec 0030b): stored token use, expired token
//! refresh once, persisted refresh, auth status surfaced.

use omnicode_mcp::McpClient;
use omnicode_mcp::config::{CommonConfig, RemoteConfig, ServerConfig};
use omnicode_mcp::oauth::{OAuthEntry, OAuthStore, TokenBundle, canonical_server_key};
use omnicode_mcp::oauth_token::now_secs;

mod oauth_support;
use oauth_support::{MockMode, start_oauth_mock};

#[tokio::test]
async fn http_oauth_uses_token_and_refreshes_expired_token_once() {
    let server = start_oauth_mock(MockMode::Normal);
    let dir = tempfile::tempdir().unwrap();
    let store_path = dir.path().join("oauth/mcp.json");
    let key = canonical_server_key(&server.mcp_url).unwrap();
    let expired = now_secs() - 10;
    let mut store = OAuthStore::default();
    store
        .set(
            &server.mcp_url,
            OAuthEntry {
                server_url: key,
                resource: Some(server.mcp_url.clone()),
                issuer: Some(server.base.clone()),
                authorization_endpoint: Some(format!("{}/authorize", server.base)),
                token_endpoint: format!("{}/token", server.base),
                registration_endpoint: Some(format!("{}/register", server.base)),
                revocation_endpoint: Some(format!("{}/revoke", server.base)),
                client_id: "client-1".into(),
                client_secret: Some("secret-1".into()),
                redirect_uri: Some("http://127.0.0.1:1/callback".into()),
                scope: Some("mcp".into()),
                token: Some(TokenBundle {
                    access_token: "access-1".into(),
                    refresh_token: Some("refresh-1".into()),
                    expires_at: Some(expired),
                    scope: Some("mcp".into()),
                    token_type: Some("Bearer".into()),
                }),
                updated_at: expired,
            },
        )
        .unwrap();
    store.write(&store_path).unwrap();

    let cfg = ServerConfig::Http(RemoteConfig {
        url: server.mcp_url.clone(),
        headers: Default::default(),
        auth: Some("oauth".into()),
        bearer_token_env_var: None,
        allow_private_network: Some(true),
        common: CommonConfig {
            tool_timeout_ms: Some(3_000),
            startup_timeout_ms: Some(3_000),
            ..Default::default()
        },
    });
    let client = McpClient::connect_with_oauth_store("oauth", &cfg, dir.path(), Some(&store_path))
        .await
        .unwrap();
    assert_eq!(client.server_info()["name"], "oauth-mcp");
    assert_eq!(
        server
            .refresh_count
            .load(std::sync::atomic::Ordering::SeqCst),
        1,
        "expired token must refresh once"
    );
    {
        let requests = server.requests.lock().unwrap();
        let token = requests
            .iter()
            .find(|request| request.path == "/token")
            .expect("refresh token request");
        assert_eq!(token.form()["grant_type"], "refresh_token");
        assert_eq!(token.form()["refresh_token"], "refresh-1");
        let mcp = requests
            .iter()
            .find(|request| request.path == "/mcp")
            .expect("MCP request");
        assert_eq!(mcp.header("authorization"), Some("Bearer access-2"));
    }
    let refreshed = OAuthStore::read(&store_path)
        .unwrap()
        .get(&server.mcp_url)
        .unwrap()
        .token
        .clone()
        .unwrap();
    assert_eq!(refreshed.access_token, "access-2");
    assert_eq!(refreshed.refresh_token.as_deref(), Some("refresh-1"));
    let status = client.oauth_status().expect("oauth status").unwrap();
    assert!(status.has_tokens && status.has_refresh_token && !status.expired);
    assert_eq!(status.client_id.as_deref(), Some("client-1"));

    // A fresh client reuses the refreshed token without another refresh.
    let second = McpClient::connect_with_oauth_store("oauth", &cfg, dir.path(), Some(&store_path))
        .await
        .unwrap();
    assert_eq!(second.server_info()["name"], "oauth-mcp");
    assert_eq!(
        server
            .refresh_count
            .load(std::sync::atomic::Ordering::SeqCst),
        1,
        "valid token must not refresh again"
    );
    let requests = server.requests.lock().unwrap();
    let mcp_requests: Vec<_> = requests
        .iter()
        .filter(|request| request.path == "/mcp")
        .collect();
    assert_eq!(mcp_requests.len(), 4); // initialize + initialized notification per client
    assert!(
        mcp_requests
            .iter()
            .all(|request| request.header("authorization") == Some("Bearer access-2"))
    );
}
