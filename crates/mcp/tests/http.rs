use std::sync::Arc;

use omnicode_mcp::McpClient;
use omnicode_mcp::config::RemoteConfig;
use omnicode_mcp::transport::Transport;
use omnicode_mcp::transport_http::HttpTransport;
use serde_json::{Value, json};

mod http_support;
use http_support::{MockResponse, Recorded, remote, response_for, serve};
#[tokio::test]
async fn http_json_roundtrip_session_id_and_delete_on_close() {
    let (url, requests) = serve(Arc::new(|req| match req.method.as_str() {
        "DELETE" => MockResponse::empty(204),
        _ => response_for(req, true),
    }));
    let dir = tempfile::tempdir().unwrap();
    let cfg = remote(&url, Default::default());
    let client = McpClient::connect("remote", &cfg, dir.path())
        .await
        .unwrap();
    assert!(client.capabilities().tools);
    assert_eq!(client.server_info()["name"], "http-mock");
    let tools = client.list_tools().await.unwrap();
    assert_eq!(tools[0].name, "echo");
    let result = client
        .call_tool("echo", json!({"text": "hello http"}), None)
        .await
        .unwrap();
    assert!(!result.is_error);
    assert_eq!(result.text(), "hello http");
    client.close().await.unwrap();
    // Closing again is idempotent (session id already cleared).
    client.close().await.unwrap();

    let reqs = requests.lock().unwrap();
    assert!(!reqs.is_empty());
    let init = &reqs[0];
    assert_eq!(init.method, "POST");
    assert_eq!(init.path, "/mcp");
    assert_eq!(
        init.header("accept"),
        Some("application/json, text/event-stream")
    );
    assert_eq!(init.header("content-type"), Some("application/json"));
    assert_eq!(init.header("mcp-protocol-version"), Some("2025-06-18"));
    assert_eq!(init.header("x-tenant"), Some("acme"));
    assert!(init.header("mcp-session-id").is_none());
    assert_eq!(init.json()["method"], "initialize");

    // Notification + subsequent calls carry the session id.
    let initialized = reqs
        .iter()
        .find(|r| r.json()["method"] == "notifications/initialized")
        .expect("initialized notification posted");
    assert_eq!(initialized.header("mcp-session-id"), Some("sess-123"));
    let list = reqs
        .iter()
        .find(|r| r.json()["method"] == "tools/list")
        .expect("tools/list posted");
    assert_eq!(list.header("mcp-session-id"), Some("sess-123"));

    let deletes: Vec<&Recorded> = reqs.iter().filter(|r| r.method == "DELETE").collect();
    assert_eq!(deletes.len(), 1, "one DELETE on close");
    assert_eq!(deletes[0].path, "/mcp");
    assert_eq!(deletes[0].header("mcp-session-id"), Some("sess-123"));
}

#[tokio::test]
async fn http_sse_response_and_notification_queue() {
    let (url, requests) = serve(Arc::new(|req| {
        let body = req.json();
        let id = body.get("id").cloned().unwrap_or(json!(1));
        match body.get("method").and_then(Value::as_str).unwrap_or("") {
            "initialize" => {
                let sse = format!(
                    ": keepalive\n\ndata: {}\n\n",
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": "2025-06-18",
                            "capabilities": {"tools": {}},
                            "serverInfo": {"name": "sse-mock", "version": "1.0"}
                        }
                    })
                );
                MockResponse::sse(sse).header("Mcp-Session-Id", "sse-session")
            }
            "tools/call" => {
                let sse = format!(
                    "event: message\ndata: {}\n\ndata: {}\n\n",
                    json!({"jsonrpc":"2.0","method":"notifications/message","params":{"level":"info","data":"working"}}),
                    json!({"jsonrpc":"2.0","id":id,"result":{"content":[{"type":"text","text":"from sse"}],"isError":false}})
                );
                MockResponse::sse(sse)
            }
            _ => response_for(req, false),
        }
    }));
    let dir = tempfile::tempdir().unwrap();
    let cfg = remote(&url, Default::default());
    let client = McpClient::connect("sse", &cfg, dir.path()).await.unwrap();
    assert_eq!(client.server_info()["name"], "sse-mock");
    let result = client
        .call_tool("echo", json!({"text": "ignored"}), None)
        .await
        .unwrap();
    assert_eq!(result.text(), "from sse");
    client.close().await.unwrap();

    let reqs = requests.lock().unwrap();
    let call = reqs
        .iter()
        .find(|r| r.json()["method"] == "tools/call")
        .expect("tools/call posted");
    assert_eq!(call.header("mcp-session-id"), Some("sse-session"));
}

#[tokio::test]
async fn http_transport_queues_server_notifications_from_sse() {
    let (url, _requests) = serve(Arc::new(|req| {
        let body = req.json();
        let id = body.get("id").cloned().unwrap_or(json!(1));
        let sse = format!(
            "data: {}\n\ndata: {}\n\n",
            json!({"jsonrpc":"2.0","method":"notifications/progress","params":{"progress":1}}),
            json!({"jsonrpc":"2.0","id":id,"result":{"ok":true}})
        );
        MockResponse::sse(sse)
    }));
    let cfg = RemoteConfig {
        url,
        headers: Default::default(),
        auth: None,
        bearer_token_env_var: None,
        allow_private_network: Some(true),
        common: Default::default(),
    };
    let transport = HttpTransport::new(&cfg, "HTTP").unwrap();
    let result = transport.request("ping", json!({}), 2_000).await.unwrap();
    assert_eq!(result["ok"], true);
    let notifications = transport.drain_notifications();
    assert_eq!(notifications.len(), 1);
    assert_eq!(
        notifications[0].method.as_deref(),
        Some("notifications/progress")
    );
    assert!(transport.drain_notifications().is_empty());
    transport.close().await.unwrap();
}
