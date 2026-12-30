//! Tokio mock legacy SSE MCP server for transport tests (spec 0030b).
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{Mutex as AsyncMutex, mpsc};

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

pub enum Mode {
    Normal,
    ReconnectAfterFirstGet,
    BadContentType,
    MalformedEndpoint,
}

pub struct SseServer {
    pub url: String,
    pub requests: Arc<Mutex<Vec<Recorded>>>,
    pub get_count: Arc<AtomicUsize>,
}

pub async fn start_sse_server(mode: Mode) -> SseServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let get_count = Arc::new(AtomicUsize::new(0));
    let stream_tx: Arc<AsyncMutex<Option<mpsc::UnboundedSender<String>>>> =
        Arc::new(AsyncMutex::new(None));
    let pending: Arc<AsyncMutex<Vec<String>>> = Arc::new(AsyncMutex::new(Vec::new()));
    let mode = Arc::new(mode);
    let reqs = requests.clone();
    let gets = get_count.clone();
    tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                break;
            };
            let reqs = reqs.clone();
            let gets = gets.clone();
            let stream_tx = stream_tx.clone();
            let pending = pending.clone();
            let mode = mode.clone();
            tokio::spawn(async move {
                handle_connection(socket, reqs, gets, stream_tx, pending, mode).await;
            });
        }
    });
    SseServer {
        url: format!("http://{addr}/sse"),
        requests,
        get_count,
    }
}

async fn read_http_request(socket: &mut tokio::net::TcpStream) -> Option<Recorded> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut head_end = None;
    let mut content_length = 0usize;
    loop {
        let n = socket.read(&mut chunk).await.ok()?;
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

fn rpc_response(body: &Value) -> Option<String> {
    let id = body.get("id")?;
    let method = body.get("method").and_then(Value::as_str)?;
    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "sse-mock", "version": "1.0"}
        }),
        "tools/list" => json!({
            "tools": [{
                "name": "echo",
                "description": "echo text",
                "inputSchema": {"type": "object"}
            }]
        }),
        "tools/call" => {
            let text = body["params"]["arguments"]["text"].as_str().unwrap_or("");
            json!({
                "content": [{"type": "text", "text": text}],
                "isError": false
            })
        }
        "ping" => json!({}),
        _ => return None,
    };
    Some(format!(
        "event: message\ndata: {}\n\n",
        json!({"jsonrpc": "2.0", "id": id, "result": result})
    ))
}

async fn deliver(
    mut event: String,
    stream_tx: &AsyncMutex<Option<mpsc::UnboundedSender<String>>>,
    pending: &AsyncMutex<Vec<String>>,
) {
    let slot = stream_tx.lock().await;
    if let Some(tx) = slot.as_ref() {
        match tx.send(event) {
            Ok(()) => return,
            Err(error) => event = error.0,
        }
    }
    drop(slot);
    pending.lock().await.push(event);
}

async fn handle_connection(
    mut socket: tokio::net::TcpStream,
    requests: Arc<Mutex<Vec<Recorded>>>,
    get_count: Arc<AtomicUsize>,
    stream_tx: Arc<AsyncMutex<Option<mpsc::UnboundedSender<String>>>>,
    pending: Arc<AsyncMutex<Vec<String>>>,
    mode: Arc<Mode>,
) {
    let Some(req) = read_http_request(&mut socket).await else {
        return;
    };
    requests.lock().unwrap().push(req.clone());
    if req.method == "GET" && req.path == "/sse" {
        let index = get_count.fetch_add(1, Ordering::SeqCst) + 1;
        match *mode {
            Mode::BadContentType => {
                let body = "not an event stream";
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
                return;
            }
            Mode::MalformedEndpoint => {
                let _ = socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\nevent: endpoint\ndata: ftp://bad.invalid/messages\n\n",
                    )
                    .await;
                return;
            }
            Mode::ReconnectAfterFirstGet | Mode::Normal => {}
        }
        let _ = socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\n",
            )
            .await;
        let close_immediately = matches!(*mode, Mode::ReconnectAfterFirstGet) && index == 1;
        let endpoint_event = if index == 1 {
            "id: 10\nevent: endpoint\ndata: /messages\n\n".to_string()
        } else {
            "event: endpoint\ndata: /messages\n\n".to_string()
        };
        let _ = socket.write_all(endpoint_event.as_bytes()).await;
        if close_immediately {
            let _ = socket.shutdown().await;
            return;
        }
        let (tx, mut rx) = mpsc::unbounded_channel();
        *stream_tx.lock().await = Some(tx);
        let queued: Vec<String> = pending.lock().await.drain(..).collect();
        for event in queued {
            let _ = socket.write_all(event.as_bytes()).await;
        }
        while let Some(event) = rx.recv().await {
            if socket.write_all(event.as_bytes()).await.is_err() {
                break;
            }
            let _ = socket.flush().await;
        }
    } else if req.method == "POST" && req.path.starts_with("/messages") {
        let response = "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = socket.write_all(response.as_bytes()).await;
        if let Some(event) = rpc_response(&req.json()) {
            deliver(event, &stream_tx, &pending).await;
        }
    } else {
        let response = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = socket.write_all(response.as_bytes()).await;
    }
}
