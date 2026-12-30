//! SDK bridge list_changed refresh (spec 0030c): notifications refresh the
//! tool registry so added tools appear and removed tools disappear.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use omnicode_sdk::mcp_bridge::attach_servers_with_config;
use omnicode_sdk::tools::registry::Registry;
use serde_json::{Value, json};

fn tool(name: &str) -> Value {
    json!({"name": name, "description": name, "inputSchema": {"type": "object"}})
}

fn read_request(stream: &mut std::net::TcpStream) -> Option<(String, String, String)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut head_end = None;
    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if head_end.is_none() {
            head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
        }
        if let Some(end) = head_end {
            let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
            let cl = head
                .lines()
                .find_map(|line| {
                    line.strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            if buf.len() >= end + cl {
                let head_text = String::from_utf8_lossy(&buf[..end]).to_string();
                let path = head_text
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                let body = String::from_utf8_lossy(&buf[end..end + cl]).to_string();
                return Some((path, head_text, body));
            }
        }
    }
    None
}

fn http_response(status: u16, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn serve_mcp() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Some((_path, _head, body)) = read_request(&mut stream) else {
                continue;
            };
            let value: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let method = value.get("method").and_then(Value::as_str).unwrap_or("");
            let id = value.get("id").cloned().unwrap_or(json!(1));
            let response = match method {
                "initialize" => http_response(
                    200,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": "2025-06-18",
                            "capabilities": {"tools": {}},
                            "serverInfo": {"name": "list-changed", "version": "1.0"}
                        }
                    })
                    .to_string(),
                ),
                "tools/list" => {
                    let index = counter.fetch_add(1, Ordering::SeqCst);
                    let tools = match index {
                        0 => vec![tool("echo")],
                        1 => vec![tool("echo"), tool("added")],
                        _ => vec![tool("added")],
                    };
                    http_response(
                        200,
                        &json!([
                            {"jsonrpc": "2.0", "method": "notifications/tools/list_changed"},
                            {"jsonrpc": "2.0", "id": id, "result": {"tools": tools}}
                        ])
                        .to_string(),
                    )
                }
                _ => http_response(202, ""),
            };
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://{addr}/mcp"), calls)
}

#[tokio::test]
async fn refresh_registry_updates_mcp_tools_from_list_changed() {
    let (url, _calls) = serve_mcp();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mcp = json!({
        "mcpServers": {
            "dyn": {
                "transport": "http",
                "url": url,
                "allow_private_network": true,
                "tool_timeout_ms": 3000
            }
        }
    });
    std::fs::write(home.join("mcp.json"), mcp.to_string()).unwrap();

    let config = omnicode_config::Config::default();
    let mut registry = Registry::new();
    let connections = attach_servers_with_config(&home, &work, &config, &mut registry)
        .await
        .unwrap();
    assert!(connections.errors.is_empty(), "{:?}", connections.errors);
    assert_eq!(connections.connected, vec![("dyn".to_string(), 1)]);
    assert!(registry.resolve("mcp__dyn__echo").is_some());
    assert!(registry.resolve("mcp__dyn__added").is_none());

    let changes = connections.refresh_registry(&mut registry).await;
    assert_eq!(changes.tools, vec!["dyn".to_string()]);
    assert!(registry.resolve("mcp__dyn__echo").is_some());
    assert!(registry.resolve("mcp__dyn__added").is_some());

    let changes = connections.refresh_registry(&mut registry).await;
    assert_eq!(changes.tools, vec!["dyn".to_string()]);
    assert!(
        registry.resolve("mcp__dyn__echo").is_none(),
        "removed tool disappears from registry"
    );
    assert!(registry.resolve("mcp__dyn__added").is_some());
    connections.close().await;
}
