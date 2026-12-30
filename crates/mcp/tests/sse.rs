//! Legacy SSE MCP transport tests (spec 0030b): endpoint event, POST
//! round-trips, reconnect backoff + Last-Event-ID, typed bad-stream/policy
//! errors.

use omnicode_mcp::McpClient;
use omnicode_mcp::config::{CommonConfig, RemoteConfig, ServerConfig};
use omnicode_mcp::protocol::McpError;
use serde_json::json;

mod sse_support;
use sse_support::{Mode, start_sse_server};

fn sse_config(url: &str, allow_private: Option<bool>, tool_timeout_ms: u64) -> ServerConfig {
    ServerConfig::Sse(RemoteConfig {
        url: url.to_string(),
        headers: [("X-Tenant".to_string(), "acme".to_string())]
            .into_iter()
            .collect(),
        auth: None,
        bearer_token_env_var: None,
        allow_private_network: allow_private,
        common: CommonConfig {
            tool_timeout_ms: Some(tool_timeout_ms),
            ..Default::default()
        },
    })
}

#[tokio::test]
async fn legacy_sse_streams_endpoint_events_and_calls_tools() {
    let server = start_sse_server(Mode::Normal).await;
    let dir = tempfile::tempdir().unwrap();
    let cfg = sse_config(&server.url, Some(true), 3_000);
    let client = McpClient::connect("legacy", &cfg, dir.path())
        .await
        .unwrap();
    assert!(client.capabilities().tools);
    assert_eq!(client.server_info()["name"], "sse-mock");
    let tools = client.list_tools().await.unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "echo");
    let result = client
        .call_tool("echo", json!({"text": "hello sse"}), None)
        .await
        .unwrap();
    assert_eq!(result.text(), "hello sse");
    client.ping().await.unwrap();
    client.close().await.unwrap();
    client.close().await.unwrap();

    let requests = server.requests.lock().unwrap().clone();
    let get = requests
        .iter()
        .find(|request| request.method == "GET")
        .expect("SSE GET recorded");
    assert_eq!(get.path, "/sse");
    assert_eq!(get.header("accept"), Some("text/event-stream"));
    assert_eq!(get.header("x-tenant"), Some("acme"));
    let posts: Vec<&sse_support::Recorded> = requests
        .iter()
        .filter(|request| request.method == "POST")
        .collect();
    assert!(posts.iter().any(|post| post.path == "/messages"));
    assert!(posts.iter().all(|post| post.path == "/messages"));
    assert!(
        posts
            .iter()
            .any(|post| post.json()["method"] == "initialize")
    );
    assert!(
        posts
            .iter()
            .any(|post| post.json()["method"] == "notifications/initialized")
    );
    assert!(
        posts
            .iter()
            .any(|post| post.json()["method"] == "tools/list")
    );
    assert!(
        posts
            .iter()
            .any(|post| post.json()["method"] == "tools/call")
    );
    assert!(posts.iter().any(|post| post.json()["method"] == "ping"));
    assert_eq!(posts[0].header("content-type"), Some("application/json"));
    assert_eq!(posts[0].header("x-tenant"), Some("acme"));
}

#[tokio::test]
async fn legacy_sse_reconnects_with_last_event_id() {
    let server = start_sse_server(Mode::ReconnectAfterFirstGet).await;
    let dir = tempfile::tempdir().unwrap();
    let cfg = sse_config(&server.url, Some(true), 5_000);
    let client = McpClient::connect("reconnect", &cfg, dir.path())
        .await
        .unwrap();
    assert!(client.capabilities().tools);
    let tools = client.list_tools().await.unwrap();
    assert_eq!(tools[0].name, "echo");
    client.close().await.unwrap();

    let requests = server.requests.lock().unwrap().clone();
    let gets: Vec<&sse_support::Recorded> = requests
        .iter()
        .filter(|request| request.method == "GET")
        .collect();
    assert!(
        gets.len() >= 2,
        "client must reconnect; GET count {}",
        gets.len()
    );
    assert!(gets[0].header("last-event-id").is_none());
    assert_eq!(gets[1].header("last-event-id"), Some("10"));
    assert!(server.get_count.load(std::sync::atomic::Ordering::SeqCst) >= 2);
}

#[tokio::test]
async fn legacy_sse_bad_stream_and_policy_errors_are_typed() {
    let dir = tempfile::tempdir().unwrap();
    let bad = start_sse_server(Mode::BadContentType).await;
    let err = McpClient::connect("bad", &sse_config(&bad.url, Some(true), 1_500), dir.path())
        .await
        .err()
        .expect("non-SSE response must fail");
    assert!(matches!(err, McpError::Protocol(_)), "{err}");
    assert!(err.to_string().contains("text/event-stream"), "{err}");

    let malformed = start_sse_server(Mode::MalformedEndpoint).await;
    let err = McpClient::connect(
        "malformed",
        &sse_config(&malformed.url, Some(true), 1_500),
        dir.path(),
    )
    .await
    .err()
    .expect("malformed endpoint must fail");
    assert!(matches!(err, McpError::Policy(_)), "{err}");

    // Private target refused by default, credentials always refused.
    let err = McpClient::connect(
        "private",
        &sse_config("http://127.0.0.1:9999/sse", None, 500),
        dir.path(),
    )
    .await
    .err()
    .unwrap();
    assert!(matches!(err, McpError::Policy(_)), "{err}");
    let err = McpClient::connect(
        "creds",
        &sse_config("http://user:secret@127.0.0.1:9999/sse", Some(true), 500),
        dir.path(),
    )
    .await
    .err()
    .unwrap();
    assert!(matches!(err, McpError::Policy(_)), "{err}");
}
