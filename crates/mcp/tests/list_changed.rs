//! `notifications/tools/list_changed` pool refresh test (spec 0030c): added
//! tools appear and removed tools disappear without reconnecting.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use omnicode_mcp::config::CommonConfig;
use omnicode_mcp::pool::Pool;
use serde_json::{Value, json};

mod http_support;
use http_support::{MockResponse, remote, serve};

fn tool(name: &str) -> Value {
    json!({"name": name, "description": name, "inputSchema": {"type": "object"}})
}

#[tokio::test]
async fn pool_refreshes_tools_on_list_changed_add_and_remove() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let (url, _requests) = serve(Arc::new(move |req| {
        let body = req.json();
        let id = body.get("id").cloned().unwrap_or(json!(1));
        let method = body.get("method").and_then(Value::as_str).unwrap_or("");
        match method {
            "initialize" => MockResponse::json(
                200,
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "protocolVersion": "2025-06-18",
                        "capabilities": {"tools": {}, "resources": {}, "prompts": {}},
                        "serverInfo": {"name": "dyn", "version": "1.0"}
                    }
                }),
            ),
            "tools/list" => {
                let index = counter.fetch_add(1, Ordering::SeqCst);
                let tools = match index {
                    0 => vec![tool("echo")],
                    1 => vec![tool("echo"), tool("added")],
                    _ => vec![tool("added")],
                };
                // Batched notification + response: transport queues the
                // notification and returns the response.
                MockResponse::json(
                    200,
                    json!([
                        {"jsonrpc": "2.0", "method": "notifications/tools/list_changed"},
                        {"jsonrpc": "2.0", "method": "notifications/prompts/list_changed"},
                        {"jsonrpc": "2.0", "method": "notifications/resources/list_changed"},
                        {"jsonrpc": "2.0", "id": id, "result": {"tools": tools}}
                    ]),
                )
            }
            _ if body.get("id").is_none() => MockResponse::empty(202),
            _ => MockResponse::json(
                200,
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "no"}}),
            ),
        }
    }));
    let dir = tempfile::tempdir().unwrap();
    let cfg = remote(
        &url,
        CommonConfig {
            tool_timeout_ms: Some(2_000),
            ..Default::default()
        },
    );
    let pool = Pool::new(dir.path());
    pool.add("dyn", cfg).await;
    let client = pool.connect("dyn").await.unwrap();
    assert_eq!(pool.tools("dyn").await.len(), 1);
    assert_eq!(pool.tools("dyn").await[0].name, "echo");

    let first = pool.refresh_changed().await;
    assert_eq!(first.tools, vec!["dyn".to_string()]);
    assert_eq!(first.prompts, vec!["dyn".to_string()]);
    assert_eq!(first.resources, vec!["dyn".to_string()]);
    assert!(!first.is_empty());
    let tools = pool.tools("dyn").await;
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(names, vec!["echo", "added"]);

    let second = pool.refresh_changed().await;
    assert_eq!(second.tools, vec!["dyn".to_string()]);
    let tools = pool.tools("dyn").await;
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(names, vec!["added"], "removed tool disappears");
    assert!(
        client.drain_notifications().iter().any(|message| {
            message.method.as_deref() == Some("notifications/tools/list_changed")
        })
    );
    pool.close_all().await;
}
