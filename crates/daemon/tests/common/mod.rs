//! Shared raw-HTTP client and daemon fixtures for daemon integration tests.

#![allow(dead_code)]

pub mod cassette;
pub mod provider;
pub mod sim;
pub mod turn;
pub mod ws;

use std::path::{Path, PathBuf};
use std::time::Duration;

use omnicode_daemon::{DaemonOptions, RunningDaemon};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
#[cfg(unix)]
use tokio::net::UnixStream;

/// A daemon running on a fresh private home inside a temp directory.
pub struct TestDaemon {
    pub daemon: RunningDaemon,
    pub root: tempfile::TempDir,
}

impl TestDaemon {
    /// The `OMNICODE_HOME`-style directory owned by the daemon (created 0700).
    pub fn home_dir(&self) -> PathBuf {
        self.root.path().join("home")
    }

    pub fn port(&self) -> u16 {
        self.daemon.http_addr().port()
    }

    pub fn host_header(&self) -> String {
        format!("127.0.0.1:{}", self.port())
    }

    pub fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port())
    }

    pub fn token(&self) -> &str {
        self.daemon.token()
    }
}

/// Start a daemon with default options.
pub async fn start_daemon() -> TestDaemon {
    start_with(|_| {}).await
}

/// Start a daemon after letting the test adjust its options.
pub async fn start_with(configure: impl FnOnce(&mut DaemonOptions)) -> TestDaemon {
    let root = tempfile::tempdir().expect("tempdir");
    let home = root.path().join("home");
    let mut options = DaemonOptions::new(&home);
    configure(&mut options);
    let daemon = omnicode_daemon::start(options).await.expect("daemon start");
    TestDaemon { daemon, root }
}

/// Minimal HTTP/1.1 request builder for raw TCP and UDS requests.
pub struct HttpRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpRequest {
    pub fn new(method: &str, path: &str) -> Self {
        Self {
            method: method.to_string(),
            path: path.to_string(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    pub fn bearer(self, token: &str) -> Self {
        self.header("authorization", &format!("Bearer {token}"))
    }

    pub fn cookie(self, value: &str) -> Self {
        self.header("cookie", &format!("omnicode_session={value}"))
    }

    pub fn raw_body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }

    pub fn json_body(self, value: &Value) -> Self {
        self.header("content-type", "application/json")
            .raw_body(serde_json::to_vec(value).expect("json encode"))
    }
}

/// Parsed HTTP response.
#[derive(Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|error| panic!("invalid JSON ({error}): {}", self.text()))
    }
}

fn encode(request: &HttpRequest, default_host: &str) -> Vec<u8> {
    let has = |name: &str| {
        request
            .headers
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case(name))
    };
    let mut out = format!("{} {} HTTP/1.1\r\n", request.method, request.path);
    if !has("host") {
        out.push_str(&format!("host: {default_host}\r\n"));
    }
    if !has("connection") {
        out.push_str("connection: close\r\n");
    }
    if !request.body.is_empty() && !has("content-length") && !has("transfer-encoding") {
        out.push_str(&format!("content-length: {}\r\n", request.body.len()));
    }
    for (name, value) in &request.headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(&request.body);
    bytes
}

fn parse_response(raw: &[u8]) -> HttpResponse {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap_or_else(|| {
            panic!(
                "no header terminator in response: {:?}",
                String::from_utf8_lossy(raw)
            )
        });
    let head = String::from_utf8_lossy(&raw[..split]);
    let body = raw[split + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().expect("status line");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("bad status line: {status_line}"));
    let headers = lines
        .filter_map(|line| {
            line.split_once(':')
                .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
        })
        .collect();
    HttpResponse {
        status,
        headers,
        body,
    }
}

/// Send a request over the loopback TCP listener.
pub async fn send(daemon: &TestDaemon, request: HttpRequest) -> HttpResponse {
    let addr = daemon.daemon.http_addr();
    let mut stream = TcpStream::connect(addr).await.expect("connect tcp");
    let default_host = format!("127.0.0.1:{}", addr.port());
    let bytes = encode(&request, &default_host);
    // A daemon that refuses (e.g. body too large) may reset the connection
    // before the whole request is written: finish writing best-effort, then
    // read whatever response made it out.
    let _ = stream.write_all(&bytes).await;
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw).await;
    parse_response(&raw)
}

/// Send a request over the Unix domain socket listener.
#[cfg(unix)]
pub async fn send_uds(daemon: &TestDaemon, request: HttpRequest) -> HttpResponse {
    let path = daemon
        .daemon
        .socket_path()
        .expect("daemon has a socket path")
        .to_path_buf();
    let mut stream = UnixStream::connect(&path).await.expect("connect uds");
    let default_host = format!("127.0.0.1:{}", daemon.port());
    let bytes = encode(&request, &default_host);
    stream.write_all(&bytes).await.expect("write uds");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.expect("read uds");
    parse_response(&raw)
}

/// GET without credentials.
pub async fn get(daemon: &TestDaemon, path: &str) -> HttpResponse {
    send(daemon, HttpRequest::new("GET", path)).await
}

/// POST a JSON value without credentials.
pub async fn post_json<T: Serialize>(daemon: &TestDaemon, path: &str, body: &T) -> HttpResponse {
    let bytes = serde_json::to_vec(body).expect("json encode");
    send(
        daemon,
        HttpRequest::new("POST", path)
            .header("content-type", "application/json")
            .raw_body(bytes),
    )
    .await
}

/// Extract the `omnicode_session` value from the response `set-cookie` header.
pub fn session_cookie_value(response: &HttpResponse) -> String {
    let set_cookie = response.header("set-cookie").expect("set-cookie header");
    let pair = set_cookie.split(';').next().expect("cookie pair");
    pair.strip_prefix("omnicode_session=")
        .unwrap_or_else(|| panic!("unexpected cookie: {set_cookie}"))
        .to_string()
}

/// Exchange a secret for a session cookie; empty cookie when exchange fails.
pub async fn exchange(
    daemon: &TestDaemon,
    token: &str,
    grant: Option<&str>,
) -> (HttpResponse, String) {
    let mut body = json!({ "token": token });
    if let Some(grant) = grant {
        body["grant"] = json!(grant);
    }
    let response = post_json(daemon, "/api/v1/auth/exchange", &body).await;
    let cookie = if response.status == 200 {
        session_cookie_value(&response)
    } else {
        String::new()
    };
    (response, cookie)
}

/// Assert a success envelope and return its `data` object.
pub fn assert_ok(response: &HttpResponse, status: u16) -> Value {
    assert_eq!(
        response.status,
        status,
        "unexpected status, body: {}",
        response.text()
    );
    let body = response.json();
    assert_eq!(body["ok"], true, "body: {}", response.text());
    let request_id = body["request_id"].as_str().expect("request_id");
    assert!(!request_id.is_empty());
    assert_eq!(response.header("x-request-id"), Some(request_id));
    body["data"].clone()
}

/// Assert an error envelope with `status` and `code`, plus request-id echo.
pub fn assert_error(response: &HttpResponse, status: u16, code: &str) {
    assert_eq!(
        response.status,
        status,
        "unexpected status, body: {}",
        response.text()
    );
    let body = response.json();
    assert_eq!(body["ok"], false, "body: {}", response.text());
    assert_eq!(body["error"]["code"], code, "body: {}", response.text());
    assert!(
        body["error"]["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty()),
        "missing message: {}",
        response.text()
    );
    let request_id = body["request_id"].as_str().expect("request_id");
    assert!(!request_id.is_empty());
    assert_eq!(response.header("x-request-id"), Some(request_id));
}

/// Await daemon shutdown with a bounded timeout.
pub async fn wait_shutdown(daemon: RunningDaemon) -> Result<(), String> {
    match tokio::time::timeout(Duration::from_secs(5), daemon.wait()).await {
        Ok(result) => result.map_err(|error| error.to_string()),
        Err(_) => Err("daemon did not stop within 5s".to_string()),
    }
}

/// `Path` helper for tests that need a borrowable path.
pub fn path_str(path: &Path) -> String {
    path.display().to_string()
}

/// Build an authenticated request with `x-omnicode-client-*` identity headers.
pub fn client_request(method: &str, path: &str, token: &str, client_id: &str) -> HttpRequest {
    HttpRequest::new(method, path)
        .bearer(token)
        .header("x-omnicode-client-id", client_id)
        .header("x-omnicode-client-name", client_id)
        .header("x-omnicode-client-ui-mode", "web")
}

/// Authenticated JSON POST with a client identity.
pub async fn post_client_json<T: Serialize>(
    daemon: &TestDaemon,
    path: &str,
    token: &str,
    client_id: &str,
    body: &T,
) -> HttpResponse {
    let bytes = serde_json::to_vec(body).expect("json encode");
    send(
        daemon,
        client_request("POST", path, token, client_id)
            .header("content-type", "application/json")
            .raw_body(bytes),
    )
    .await
}

/// Create a session via HTTP and return its id.
pub async fn create_session(daemon: &TestDaemon, token: &str, title: &str) -> String {
    let response = post_client_json(
        daemon,
        "/api/v1/sessions",
        token,
        "test-client",
        &json!({ "title": title }),
    )
    .await;
    assert_ok(&response, 201)["session"]["id"]
        .as_str()
        .expect("session id")
        .to_string()
}
