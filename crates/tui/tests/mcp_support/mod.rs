//! Minimal mock MCP + OAuth HTTP server for TUI `/mcp` action tests.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use omnicode_sdk::mcp::oauth_flow::pkce_challenge;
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
}

pub struct MockServer {
    pub base: String,
    pub mcp_url: String,
    pub requests: Arc<Mutex<Vec<Recorded>>>,
    pub expected_challenge: Arc<Mutex<Option<String>>>,
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
                if let Some(byte) = hex.and_then(|text| u8::from_str_radix(text, 16).ok()) {
                    out.push(byte);
                    index += 3;
                } else {
                    out.push(bytes[index]);
                    index += 1;
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_form(body: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for pair in body.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        out.insert(percent_decode(key), percent_decode(value));
    }
    out
}

fn read_request(stream: &mut std::net::TcpStream) -> Option<Recorded> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut head_end = None;
    let mut content_length = 0usize;
    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if head_end.is_none() {
            head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
            if let Some(end) = head_end {
                let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                content_length = head
                    .lines()
                    .find_map(|line| {
                        line.strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                    })
                    .unwrap_or(0);
            }
        }
        if let Some(end) = head_end
            && buf.len() >= end + content_length
        {
            break;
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
    let body = String::from_utf8_lossy(&buf[end..end + content_length]).to_string();
    Some(Recorded {
        method,
        path,
        headers,
        body,
    })
}

fn response(status: u16, body: &str) -> String {
    let reason = if status == 200 { "OK" } else { "Status" };
    format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

pub fn start_mock() -> MockServer {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let mcp_url = format!("{base}/mcp");
    let requests = Arc::new(Mutex::new(Vec::new()));
    let expected_challenge = Arc::new(Mutex::new(None));
    let captured = requests.clone();
    let challenge = expected_challenge.clone();
    let base_thread = base.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Some(req) = read_request(&mut stream) else {
                continue;
            };
            captured.lock().unwrap().push(req.clone());
            let payload = if req.method == "GET"
                && req.path == "/.well-known/oauth-protected-resource"
            {
                json!({
                    "resource": format!("{base_thread}/mcp"),
                    "authorization_servers": [base_thread]
                })
            } else if req.method == "GET" && req.path == "/.well-known/oauth-authorization-server" {
                json!({
                    "issuer": base_thread,
                    "authorization_endpoint": format!("{base_thread}/authorize"),
                    "token_endpoint": format!("{base_thread}/token"),
                    "registration_endpoint": format!("{base_thread}/register"),
                    "revocation_endpoint": format!("{base_thread}/revoke")
                })
            } else if req.method == "POST" && req.path == "/register" {
                json!({"client_id": "client-1", "client_secret": "secret-1"})
            } else if req.method == "POST" && req.path == "/token" {
                let form = parse_form(&req.body);
                let verifier = form.get("code_verifier").cloned().unwrap_or_default();
                let expected = challenge.lock().unwrap().clone();
                if expected
                    .as_deref()
                    .is_some_and(|value| pkce_challenge(&verifier) == value)
                {
                    json!({
                        "access_token": "access-1",
                        "refresh_token": "refresh-1",
                        "expires_in": 3600,
                        "token_type": "Bearer",
                        "scope": "mcp"
                    })
                } else {
                    json!({"error": "invalid_grant"})
                }
            } else if req.method == "POST" && req.path == "/mcp" {
                let body = req.json();
                let id = body.get("id").cloned().unwrap_or(json!(1));
                match body.get("method").and_then(Value::as_str).unwrap_or("") {
                    "initialize" => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": "2025-06-18",
                            "capabilities": {"tools": {}},
                            "serverInfo": {"name": "tui-mock", "version": "1.0"}
                        }
                    }),
                    "tools/list" => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {"tools": [{
                            "name": "echo",
                            "description": "echo",
                            "inputSchema": {"type": "object"}
                        }]}
                    }),
                    "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
                    _ => Value::Null,
                }
            } else {
                Value::Null
            };
            let (status, text) = if payload.is_null() {
                if req.path == "/mcp" {
                    (202, String::new())
                } else {
                    (404, r#"{"error":"not_found"}"#.to_string())
                }
            } else {
                (200, payload.to_string())
            };
            let _ = stream.write_all(response(status, &text).as_bytes());
            let _ = stream.flush();
        }
    });
    MockServer {
        base,
        mcp_url,
        requests,
        expected_challenge,
    }
}
