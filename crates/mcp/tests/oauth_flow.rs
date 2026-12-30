//! OAuth flow tests (spec 0030b): discovery, DCR, PKCE + loopback callback,
//! token exchange/store, expiry refresh once, revoke, status, policy refusal.

use std::collections::BTreeMap;

use omnicode_mcp::oauth::{
    OAuthEntry, OAuthStore, TokenBundle, canonical_server_key, oauth_status,
};
use omnicode_mcp::oauth_flow::{OAuthOptions, begin_login};
use omnicode_mcp::oauth_metadata::discover_metadata;
use omnicode_mcp::oauth_token::{ensure_valid_token, now_secs, revoke_oauth_token};
use omnicode_mcp::protocol::McpError;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

mod oauth_support;
use oauth_support::{MockMode, OAuthMock, start_oauth_mock};

fn query_map(url: &str) -> BTreeMap<String, String> {
    let parsed = omnicode_egress::Url::parse(url).unwrap();
    parsed
        .query_pairs()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

async fn send_callback(redirect_uri: &str, code: &str, state: &str) -> String {
    let parsed = omnicode_egress::Url::parse(redirect_uri).unwrap();
    let addr = format!("{}:{}", parsed.host_str().unwrap(), parsed.port().unwrap());
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "GET /callback?code={code}&state={state} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        parsed.host_str().unwrap()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    String::from_utf8_lossy(&response).into_owned()
}

fn requests_for(server: &OAuthMock, path: &str) -> Vec<oauth_support::Recorded> {
    server
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|request| request.path == path)
        .cloned()
        .collect()
}

#[tokio::test]
async fn oauth_flow_discovery_dcr_pkce_refresh_revoke_and_status() {
    let server = start_oauth_mock(MockMode::Normal);
    let dir = tempfile::tempdir().unwrap();
    let store_path = dir.path().join("oauth/mcp.json");
    let server_url = server.mcp_url.clone();
    let options = OAuthOptions {
        store_path: store_path.clone(),
        allow_private_network: true,
        open_browser: false,
        timeout_ms: 5_000,
    };
    let pending = begin_login(&server_url, options).await.unwrap();

    // Authorization URL carries client id, state, S256 PKCE and resource.
    let auth_url = pending.authorization_url().to_string();
    let parsed_auth = omnicode_egress::Url::parse(&auth_url).unwrap();
    assert_eq!(parsed_auth.path(), "/authorize");
    let query = query_map(&auth_url);
    assert_eq!(query["response_type"], "code");
    assert_eq!(query["client_id"], "client-1");
    assert_eq!(query["redirect_uri"], pending.redirect_uri());
    assert_eq!(query["state"], pending.state());
    assert_eq!(query["code_challenge_method"], "S256");
    assert_eq!(query["code_challenge"].len(), 43);
    assert_eq!(query["resource"], server_url);
    *server.expected_challenge.lock().unwrap() = Some(query["code_challenge"].clone());

    // Dynamic registration asserted the public-client metadata.
    let registrations = requests_for(&server, "/register");
    assert_eq!(registrations.len(), 1);
    let registration = registrations[0].json();
    assert_eq!(registration["token_endpoint_auth_method"], "none");
    assert_eq!(
        registration["grant_types"],
        serde_json::json!(["authorization_code", "refresh_token"])
    );
    assert!(
        registration["redirect_uris"][0]
            .as_str()
            .unwrap()
            .starts_with("http://127.0.0.1:")
    );

    let redirect_uri = pending.redirect_uri().to_string();
    let saved_redirect = redirect_uri.clone();
    let state = pending.state().to_string();
    let callback =
        tokio::spawn(async move { send_callback(&redirect_uri, "code-123", &state).await });
    let token = pending.wait(5_000).await.unwrap();
    let callback_response = callback.await.unwrap();
    assert!(
        callback_response.starts_with("HTTP/1.1 200 OK"),
        "{callback_response}"
    );
    assert!(callback_response.contains("authorization complete"));

    assert_eq!(token.access_token, "access-1");
    assert_eq!(token.refresh_token.as_deref(), Some("refresh-1"));
    assert_eq!(token.scope.as_deref(), Some("mcp"));
    assert!(token.expires_at.unwrap() > now_secs());
    let token_requests = requests_for(&server, "/token");
    assert_eq!(token_requests.len(), 1);
    let form = token_requests[0].form();
    assert_eq!(form["grant_type"], "authorization_code");
    assert_eq!(form["code"], "code-123");
    assert_eq!(form["client_id"], "client-1");
    assert_eq!(form["client_secret"], "secret-1");
    assert!(form["code_verifier"].len() >= 40);

    // Store is 0600 and keyed by canonical server URL.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&store_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "store mode {mode:o}");
    }
    let status = oauth_status(&store_path, &server_url, now_secs()).unwrap();
    assert!(status.has_tokens && status.has_refresh_token && !status.expired);
    assert_eq!(status.client_id.as_deref(), Some("client-1"));
    let key = canonical_server_key(&server_url).unwrap();
    let stored = OAuthStore::read(&store_path).unwrap();
    assert!(stored.entries.contains_key(&key));
    assert_eq!(
        stored.entries[&key].redirect_uri.as_deref(),
        Some(saved_redirect.as_str())
    );

    // An expired token refreshes exactly once and preserves the refresh token.
    let expired_now = token.expires_at.unwrap() + 100;
    let access = ensure_valid_token(&server_url, &store_path, true, expired_now)
        .await
        .unwrap();
    assert_eq!(access, "access-2");
    assert_eq!(
        server
            .refresh_count
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );
    let store = OAuthStore::read(&store_path).unwrap();
    let refreshed = store.get(&server_url).unwrap().token.as_ref().unwrap();
    assert_eq!(refreshed.access_token, "access-2");
    assert_eq!(refreshed.refresh_token.as_deref(), Some("refresh-1"));
    let refresh_again = ensure_valid_token(&server_url, &store_path, true, expired_now + 1)
        .await
        .unwrap();
    assert_eq!(refresh_again, "access-2");
    assert_eq!(
        server
            .refresh_count
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );
    let refresh_requests = requests_for(&server, "/token");
    let refresh_form = refresh_requests.last().unwrap().form();
    assert_eq!(refresh_form["grant_type"], "refresh_token");
    assert_eq!(refresh_form["refresh_token"], "refresh-1");

    // Revocation calls the endpoint and removes local state.
    revoke_oauth_token(&server_url, &store_path, true)
        .await
        .unwrap();
    let revoke_requests = requests_for(&server, "/revoke");
    assert_eq!(revoke_requests.len(), 1);
    let revoke_form = revoke_requests[0].form();
    assert_eq!(revoke_form["token"], "refresh-1");
    assert_eq!(revoke_form["token_type_hint"], "refresh_token");
    assert!(
        !oauth_status(&store_path, &server_url, now_secs())
            .unwrap()
            .has_tokens
    );

    // Missing and expired-without-refresh tokens are typed OAuth errors.
    let err = ensure_valid_token("http://127.0.0.1:9/other", &store_path, true, now_secs())
        .await
        .unwrap_err();
    assert!(matches!(err, McpError::OAuth(_)), "{err}");
    assert!(err.to_string().contains("run MCP OAuth login"), "{err}");
    let mut store = OAuthStore::read(&store_path).unwrap();
    store
        .set(
            &server_url,
            OAuthEntry {
                server_url: key,
                token_endpoint: format!("{}/token", server.base),
                client_id: "client-1".into(),
                token: Some(TokenBundle {
                    access_token: "old".into(),
                    refresh_token: None,
                    expires_at: Some(now_secs() - 100),
                    scope: None,
                    token_type: None,
                }),
                ..Default::default()
            },
        )
        .unwrap();
    store.write(&store_path).unwrap();
    let err = ensure_valid_token(&server_url, &store_path, true, now_secs())
        .await
        .unwrap_err();
    assert!(matches!(err, McpError::OAuth(_)), "{err}");
    assert!(err.to_string().contains("no refresh_token"), "{err}");
}

#[tokio::test]
async fn oauth_policy_refuses_private_and_credentials_urls() {
    let err = discover_metadata("http://127.0.0.1:9/mcp", false)
        .await
        .unwrap_err();
    assert!(matches!(err, McpError::Policy(_)), "{err}");
    assert!(err.to_string().contains("private"), "{err}");

    let options = OAuthOptions {
        store_path: tempfile::tempdir().unwrap().path().join("oauth/mcp.json"),
        allow_private_network: true,
        open_browser: false,
        timeout_ms: 500,
    };
    let err = begin_login("http://user:pass@127.0.0.1:9/mcp", options)
        .await
        .err()
        .expect("credentials URL must be refused");
    assert!(matches!(err, McpError::Policy(_)), "{err}");
    assert!(err.to_string().contains("credentials"), "{err}");

    // Discovery refuses a metadata endpoint carrying credentials.
    let server = start_oauth_mock(MockMode::CredentialsAuthEndpoint);
    let err = discover_metadata(&server.mcp_url, true).await.unwrap_err();
    assert!(matches!(err, McpError::Policy(_)), "{err}");
    assert!(err.to_string().contains("credentials"), "{err}");
}
