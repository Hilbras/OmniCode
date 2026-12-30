//! Local mock HTTP server helpers for MCP Streamable HTTP tests.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use omnicode_mcp::config::{CommonConfig, RemoteConfig, ServerConfig};
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct Recorded {
    pub method: String,
    pub path: String,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

impl Recorded {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

pub struct MockResponse {
    status: u16,
    content_type: Option<String>,
    headers: Vec<(String, String)>,
    body: String,
}

impl MockResponse {
    pub fn json(status: u16, value: Value) -> Self {
        Self {
            status,
            content_type: Some("application/json".into()),
            headers: Vec::new(),
            body: value.to_string(),
        }
    }
    pub fn sse(body: impl Into<String>) -> Self {
        Self {
            status: 200,
            content_type: Some("text/event-stream".into()),
            headers: Vec::new(),
            body: body.into(),
        }
    }
    pub fn empty(status: u16) -> Self {
        Self {
            status,
            content_type: None,
            headers: Vec::new(),
            body: String::new(),
        }
    }
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
}

pub type Handler = Arc<dyn Fn(&Recorded) -> MockResponse + Send + Sync>;

pub fn serve(handler: Handler) -> (String, Arc<Mutex<Vec<Recorded>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let captured = recorded.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Some(req) = read_request(&mut stream) else {
                continue;
            };
            captured.lock().unwrap().push(req.clone());
            let response = handler(&req);
            let reason = match response.status {
                200 => "OK",
                202 => "Accepted",
                204 => "No Content",
                400 => "Bad Request",
                401 => "Unauthorized",
                500 => "Internal Server Error",
                _ => "Status",
            };
            let mut head = format!("HTTP/1.1 {} {}\r\n", response.status, reason);
            if let Some(content_type) = &response.content_type {
                head.push_str(&format!("Content-Type: {content_type}\r\n"));
            }
            for (name, value) in &response.headers {
                head.push_str(&format!("{name}: {value}\r\n"));
            }
            head.push_str(&format!(
                "Content-Length: {}\r\nConnection: close\r\n\r\n",
                response.body.len()
            ));
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(response.body.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://{addr}/mcp"), recorded)
}

pub fn read_request(stream: &mut std::net::TcpStream) -> Option<Recorded> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut head_end = None;
    while let Ok(n) = stream.read(&mut chunk) {
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if head_end.is_none() {
            head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
        }
        if let Some(end) = head_end {
            let text = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
            let length = text
                .lines()
                .find_map(|line| {
                    line.strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            if buf.len() >= end + length {
                break;
            }
        }
    }
    let end = head_end?;
    let head = String::from_utf8_lossy(&buf[..end]).to_string();
    let mut lines = head.lines();
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let body = String::from_utf8_lossy(&buf[end..]).to_string();
    Some(Recorded {
        method,
        path,
        headers,
        body,
    })
}

pub fn remote(url: &str, common: CommonConfig) -> ServerConfig {
    ServerConfig::Http(RemoteConfig {
        url: url.to_string(),
        headers: [("X-Tenant".to_string(), "acme".to_string())]
            .into_iter()
            .collect(),
        auth: None,
        bearer_token_env_var: None,
        allow_private_network: Some(true),
        common,
    })
}

pub fn response_for(req: &Recorded, with_session: bool) -> MockResponse {
    let body = req.json();
    let id = body.get("id").cloned().unwrap_or(json!(1));
    let method = body.get("method").and_then(Value::as_str).unwrap_or("");
    match method {
        "initialize" => {
            let response = MockResponse::json(
                200,
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "protocolVersion": "2025-06-18",
                        "capabilities": {"tools": {}},
                        "serverInfo": {"name": "http-mock", "version": "1.0"}
                    }
                }),
            );
            if with_session {
                response.header("Mcp-Session-Id", "sess-123")
            } else {
                response
            }
        }
        "tools/list" => MockResponse::json(
            200,
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {"tools": [{
                    "name": "echo",
                    "description": "echo text",
                    "inputSchema": {"type": "object"}
                }]}
            }),
        ),
        "tools/call" => MockResponse::json(
            200,
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {"content": [{
                    "type": "text",
                    "text": body["params"]["arguments"]["text"].as_str().unwrap_or("")
                }], "isError": false}
            }),
        ),
        _ if id.is_null() || body.get("id").is_none() => MockResponse::empty(202),
        _ => MockResponse::json(
            200,
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "not found"}}),
        ),
    }
}
