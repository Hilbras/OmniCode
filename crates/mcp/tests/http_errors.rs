use std::sync::Arc;
use std::thread;
use std::time::Duration;

use omnicode_mcp::McpClient;
use omnicode_mcp::config::{RemoteConfig, ServerConfig};
use omnicode_mcp::protocol::McpError;
use omnicode_mcp::transport_http::remote_headers_with;
use serde_json::{Value, json};

mod http_support;
use http_support::{MockResponse, remote, response_for, serve};
#[test]
fn remote_headers_bearer_precedence_and_missing_env() {
    let mut cfg = RemoteConfig {
        url: "https://example.invalid/mcp".into(),
        headers: [
            ("Authorization".to_string(), "Bearer stale".to_string()),
            ("authorization".to_string(), "Bearer older".to_string()),
            ("X-Tenant".to_string(), "acme".to_string()),
        ]
        .into_iter()
        .collect(),
        auth: None,
        bearer_token_env_var: Some("MCP_TOKEN".into()),
        allow_private_network: None,
        common: Default::default(),
    };
    let headers = remote_headers_with(&cfg, "HTTP", |name| {
        (name == "MCP_TOKEN").then(|| "fresh".to_string())
    })
    .unwrap();
    assert_eq!(
        headers,
        vec![
            ("X-Tenant".to_string(), "acme".to_string()),
            ("Authorization".to_string(), "Bearer fresh".to_string()),
        ]
    );

    for lookup in [Some(String::new()), Some("   ".to_string()), None] {
        let err = remote_headers_with(&cfg, "HTTP", |_| lookup.clone()).unwrap_err();
        assert!(matches!(err, McpError::Config(_)), "{err}");
        let msg = err.to_string();
        assert!(msg.contains("MCP_TOKEN"), "{msg}");
        assert!(msg.contains("not set or is empty"), "{msg}");
    }

    cfg.bearer_token_env_var = None;
    let headers = remote_headers_with(&cfg, "HTTP", |_| None).unwrap();
    assert!(
        headers
            .iter()
            .any(|(k, v)| k == "Authorization" && v == "Bearer stale")
    );

    cfg.headers.insert("Bad Name".into(), "x".into());
    let err = remote_headers_with(&cfg, "HTTP", |_| None).unwrap_err();
    assert!(matches!(err, McpError::Config(_)), "{err}");
}

#[tokio::test]
async fn http_timeouts_and_error_mapping() {
    // Slow initialize hits startup_timeout_ms.
    let (slow_url, _) = serve(Arc::new(|req| {
        thread::sleep(Duration::from_millis(600));
        response_for(req, false)
    }));
    let dir = tempfile::tempdir().unwrap();
    let common = omnicode_mcp::config::CommonConfig {
        startup_timeout_ms: Some(120),
        tool_timeout_ms: Some(120),
        ..Default::default()
    };
    let err = McpClient::connect("slow", &remote(&slow_url, common), dir.path())
        .await
        .err()
        .expect("slow initialize times out");
    assert!(matches!(err, McpError::Timeout(120)), "{err}");

    // Slow tool call hits the per-call timeout.
    let (call_url, _) = serve(Arc::new(|req| {
        let body = req.json();
        if body.get("method").and_then(Value::as_str) == Some("tools/call") {
            thread::sleep(Duration::from_millis(600));
        }
        response_for(req, true)
    }));
    let common = omnicode_mcp::config::CommonConfig {
        tool_timeout_ms: Some(120),
        ..Default::default()
    };
    let client = McpClient::connect("calltimeout", &remote(&call_url, common), dir.path())
        .await
        .unwrap();
    let err = client
        .call_tool("echo", json!({"text": "x"}), None)
        .await
        .unwrap_err();
    assert!(matches!(err, McpError::Timeout(_)), "{err}");

    // HTTP error statuses map to McpError::Http with status + body excerpt.
    let (err_url, _) = serve(Arc::new(|_| {
        MockResponse::json(401, json!({"error": "unauthorized token"}))
    }));
    let err = McpClient::connect("err", &remote(&err_url, Default::default()), dir.path())
        .await
        .err()
        .unwrap();
    assert!(matches!(err, McpError::Http(_)), "{err}");
    let msg = err.to_string();
    assert!(msg.contains("401"), "{msg}");
    assert!(msg.contains("unauthorized token"), "{msg}");
}

#[tokio::test]
async fn http_policy_refuses_private_and_credentials_in_url() {
    let dir = tempfile::tempdir().unwrap();
    // Private target refused by default.
    let cfg = ServerConfig::Http(RemoteConfig {
        url: "http://127.0.0.1:9999/mcp".into(),
        headers: Default::default(),
        auth: None,
        bearer_token_env_var: None,
        allow_private_network: None,
        common: Default::default(),
    });
    let err = McpClient::connect("private", &cfg, dir.path())
        .await
        .err()
        .unwrap();
    assert!(matches!(err, McpError::Policy(_)), "{err}");
    assert!(err.to_string().contains("private"), "{err}");

    // Credentials in the URL are never accepted, even when private is allowed.
    let cfg = ServerConfig::Http(RemoteConfig {
        url: "http://user:secret@127.0.0.1:9999/mcp".into(),
        headers: Default::default(),
        auth: None,
        bearer_token_env_var: None,
        allow_private_network: Some(true),
        common: Default::default(),
    });
    let err = McpClient::connect("creds", &cfg, dir.path())
        .await
        .err()
        .unwrap();
    assert!(matches!(err, McpError::Policy(_)), "{err}");
    let msg = err.to_string();
    assert!(
        msg.contains("credentials") || msg.contains("username"),
        "{msg}"
    );
}
