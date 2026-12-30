//! Mock OAuth + MCP HTTP server for 0030b flow tests.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use omnicode_mcp::oauth_flow::pkce_challenge;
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
    pub fn form(&self) -> BTreeMap<String, String> {
        parse_form(&self.body)
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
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

pub fn parse_form(body: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for pair in body.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        out.insert(percent_decode(key), percent_decode(value));
    }
    out
}

pub enum MockMode {
    Normal,
    CredentialsAuthEndpoint,
}

pub struct OAuthMock {
    pub base: String,
    pub mcp_url: String,
    pub requests: Arc<Mutex<Vec<Recorded>>>,
    pub expected_challenge: Arc<Mutex<Option<String>>>,
    pub refresh_count: Arc<AtomicUsize>,
}

fn http_response(status: u16, content_type: &str, body: &str) -> String {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "Status",
    };
    format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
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

pub fn start_oauth_mock(mode: MockMode) -> OAuthMock {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let mcp_url = format!("{base}/mcp");
    let requests = Arc::new(Mutex::new(Vec::new()));
    let expected_challenge = Arc::new(Mutex::new(None));
    let refresh_count = Arc::new(AtomicUsize::new(0));
    let captured = requests.clone();
    let challenge = expected_challenge.clone();
    let refreshes = refresh_count.clone();
    let base_for_thread = base.clone();
    let mode = Arc::new(mode);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Some(req) = read_request(&mut stream) else {
                continue;
            };
            captured.lock().unwrap().push(req.clone());
            let response = if req.method == "GET"
                && req.path == "/.well-known/oauth-protected-resource"
            {
                http_response(
                    200,
                    "application/json",
                    &json!({
                        "resource": format!("{base_for_thread}/mcp"),
                        "authorization_servers": [base_for_thread]
                    })
                    .to_string(),
                )
            } else if req.method == "GET" && req.path == "/.well-known/oauth-authorization-server" {
                let auth = match *mode {
                    MockMode::Normal => format!("{base_for_thread}/authorize"),
                    MockMode::CredentialsAuthEndpoint => format!(
                        "http://user:pass@{}/authorize",
                        base_for_thread.trim_start_matches("http://")
                    ),
                };
                http_response(
                    200,
                    "application/json",
                    &json!({
                        "issuer": base_for_thread,
                        "authorization_endpoint": auth,
                        "token_endpoint": format!("{base_for_thread}/token"),
                        "registration_endpoint": format!("{base_for_thread}/register"),
                        "revocation_endpoint": format!("{base_for_thread}/revoke")
                    })
                    .to_string(),
                )
            } else if req.method == "POST" && req.path == "/register" {
                let body = req.json();
                let redirect = body["redirect_uris"][0].as_str().unwrap_or("");
                if redirect.is_empty() {
                    http_response(400, "application/json", r#"{"error":"invalid_redirect"}"#)
                } else {
                    http_response(
                        200,
                        "application/json",
                        &json!({
                            "client_id": "client-1",
                            "client_secret": "secret-1",
                            "redirect_uris": [redirect]
                        })
                        .to_string(),
                    )
                }
            } else if req.method == "POST" && req.path == "/token" {
                handle_token(&req, &challenge, &refreshes)
            } else if req.method == "POST" && req.path == "/revoke" {
                http_response(200, "application/json", "{}")
            } else if req.method == "POST" && req.path == "/mcp" {
                let body = req.json();
                let method = body.get("method").and_then(Value::as_str).unwrap_or("");
                if body.get("id").is_none() {
                    http_response(202, "application/json", "")
                } else if method == "initialize" {
                    http_response(
                        200,
                        "application/json",
                        &json!({
                            "jsonrpc": "2.0",
                            "id": body["id"],
                            "result": {
                                "protocolVersion": "2025-06-18",
                                "capabilities": {"tools": {}},
                                "serverInfo": {"name": "oauth-mcp", "version": "1.0"}
                            }
                        })
                        .to_string(),
                    )
                } else {
                    http_response(
                        200,
                        "application/json",
                        &json!({
                            "jsonrpc": "2.0",
                            "id": body["id"],
                            "result": {"tools": []}
                        })
                        .to_string(),
                    )
                }
            } else {
                http_response(404, "application/json", r#"{"error":"not_found"}"#)
            };
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    OAuthMock {
        base,
        mcp_url,
        requests,
        expected_challenge,
        refresh_count,
    }
}

fn handle_token(
    req: &Recorded,
    expected_challenge: &Arc<Mutex<Option<String>>>,
    refresh_count: &Arc<AtomicUsize>,
) -> String {
    let form = req.form();
    let grant = form.get("grant_type").map(String::as_str).unwrap_or("");
    match grant {
        "authorization_code" => {
            let verifier = form.get("code_verifier").cloned().unwrap_or_default();
            let expected = expected_challenge.lock().unwrap().clone();
            let valid = expected
                .as_deref()
                .is_some_and(|challenge| pkce_challenge(&verifier) == challenge);
            if !valid
                || form.get("code").map(String::as_str) != Some("code-123")
                || form.get("client_id").map(String::as_str) != Some("client-1")
                || form
                    .get("redirect_uri")
                    .is_none_or(|uri| !uri.starts_with("http://127.0.0.1:"))
            {
                return http_response(
                    400,
                    "application/json",
                    r#"{"error":"invalid_grant","error_description":"PKCE or code validation failed"}"#,
                );
            }
            http_response(
                200,
                "application/json",
                &json!({
                    "access_token": "access-1",
                    "refresh_token": "refresh-1",
                    "token_type": "Bearer",
                    "expires_in": 3600,
                    "scope": "mcp"
                })
                .to_string(),
            )
        }
        "refresh_token" => {
            if form.get("refresh_token").map(String::as_str) != Some("refresh-1")
                || form.get("client_id").map(String::as_str) != Some("client-1")
            {
                return http_response(
                    400,
                    "application/json",
                    r#"{"error":"invalid_grant","error_description":"bad refresh token"}"#,
                );
            }
            refresh_count.fetch_add(1, Ordering::SeqCst);
            http_response(
                200,
                "application/json",
                &json!({
                    "access_token": "access-2",
                    "token_type": "Bearer",
                    "expires_in": 7200,
                    "scope": "mcp"
                })
                .to_string(),
            )
        }
        _ => http_response(
            400,
            "application/json",
            r#"{"error":"unsupported_grant_type"}"#,
        ),
    }
}
