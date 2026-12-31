//! Minimal raw WebSocket client (RFC 6455) for daemon tests over TCP.

#![allow(dead_code)]

use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::{HttpRequest, HttpResponse, TestDaemon, parse_response, send};

pub struct WsClient {
    stream: TcpStream,
    buffer: Vec<u8>,
}

impl WsClient {
    /// Request a single-use WS ticket via HTTP (authenticated with `token`).
    pub async fn ticket(daemon: &TestDaemon, token: &str, client_id: Option<&str>) -> String {
        let mut request = HttpRequest::new("POST", "/api/v1/ws/ticket").bearer(token);
        if let Some(client_id) = client_id {
            request = request
                .header("x-omnicode-client-id", client_id)
                .header("x-omnicode-client-name", client_id)
                .header("x-omnicode-client-ui-mode", "web");
        }
        let response = send(daemon, request).await;
        assert_eq!(response.status, 200, "ticket response: {}", response.text());
        response.json()["data"]["ticket"]
            .as_str()
            .expect("ticket")
            .to_string()
    }

    /// Connect with a WS ticket; returns non-101 responses as `Err`.
    pub async fn connect_ticket(daemon: &TestDaemon, ticket: &str) -> Result<Self, HttpResponse> {
        let path = format!("/ws?ticket={ticket}");
        Self::handshake(daemon, &path, &[], None).await
    }

    /// Connect with extra handshake headers (e.g. `authorization`).
    pub async fn connect_headers(
        daemon: &TestDaemon,
        path: &str,
        headers: &[(&str, &str)],
    ) -> Result<Self, HttpResponse> {
        Self::handshake(daemon, path, headers, None).await
    }

    /// Connect with a fixed receive buffer (no autotuning), for
    /// slow-subscriber tests that rely on kernel backpressure.
    pub async fn connect_ticket_small_buffer(
        daemon: &TestDaemon,
        ticket: &str,
        recv_buffer: usize,
    ) -> Result<Self, HttpResponse> {
        let path = format!("/ws?ticket={ticket}");
        Self::handshake(daemon, &path, &[], Some(recv_buffer)).await
    }

    async fn handshake(
        daemon: &TestDaemon,
        path: &str,
        headers: &[(&str, &str)],
        recv_buffer: Option<usize>,
    ) -> Result<Self, HttpResponse> {
        let mut stream = TcpStream::connect(daemon.daemon.http_addr())
            .await
            .expect("connect tcp");
        if let Some(bytes) = recv_buffer {
            use std::os::unix::io::AsRawFd;
            let value = bytes as libc::c_int;
            // SAFETY: the socket is alive and the option buffer is valid for the call.
            let rc = unsafe {
                libc::setsockopt(
                    stream.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_RCVBUF,
                    &value as *const _ as *const libc::c_void,
                    std::mem::size_of_val(&value) as libc::socklen_t,
                )
            };
            assert_eq!(rc, 0, "set SO_RCVBUF");
        }
        let mut request = format!(
            "GET {path} HTTP/1.1\r\nhost: {}\r\nconnection: Upgrade\r\nupgrade: websocket\r\nsec-websocket-version: 13\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n",
            daemon.host_header()
        );
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        stream
            .write_all(request.as_bytes())
            .await
            .expect("write handshake");
        let mut raw = Vec::new();
        let mut chunk = [0u8; 4096];
        let header_end = loop {
            let n = stream.read(&mut chunk).await.expect("read handshake");
            assert!(n > 0, "connection closed during handshake");
            raw.extend_from_slice(&chunk[..n]);
            if let Some(pos) = raw.windows(4).position(|window| window == b"\r\n\r\n") {
                break pos;
            }
        };
        let head = String::from_utf8_lossy(&raw[..header_end]).to_string();
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse::<u16>().ok())
            .unwrap_or(0);
        if status != 101 {
            let content_length = head
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
                .and_then(|(_, value)| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            let mut body = raw[header_end + 4..].to_vec();
            while body.len() < content_length {
                let n = stream.read(&mut chunk).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..n]);
            }
            let response = parse_response(&raw[..header_end + 4]);
            let mut response = response;
            response.body = body;
            return Err(response);
        }
        Ok(Self {
            stream,
            buffer: raw[header_end + 4..].to_vec(),
        })
    }

    /// Send a JSON text frame (masked, client → server).
    pub async fn send_json(&mut self, value: &Value) {
        let payload = value.to_string();
        let frame = encode_client_frame(0x1, payload.as_bytes());
        self.stream.write_all(&frame).await.expect("write ws frame");
    }

    /// Send raw bytes on the upgraded socket (for malformed frame tests).
    pub async fn stream_write(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).await.expect("write raw frame");
    }

    /// Send a binary frame (masked, client → server).
    pub async fn send_binary(&mut self, payload: &[u8]) {
        let frame = encode_client_frame(0x2, payload);
        self.stream
            .write_all(&frame)
            .await
            .expect("write ws binary frame");
    }

    /// Receive the next binary frame within `timeout` (skipping text frames).
    pub async fn recv_binary(&mut self, timeout: Duration) -> Option<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            let (opcode, payload) = tokio::time::timeout(remaining, self.read_frame())
                .await
                .ok()??;
            match opcode {
                0x2 => return Some(payload),
                0x9 => {
                    let pong = encode_client_frame(0xA, &payload);
                    let _ = self.stream.write_all(&pong).await;
                }
                0x8 => return None,
                _ => {}
            }
        }
    }

    async fn read_frame(&mut self) -> Option<(u8, Vec<u8>)> {
        loop {
            if let Some(frame) = decode_frame(&self.buffer) {
                let (opcode, payload, consumed) = frame;
                self.buffer.drain(0..consumed);
                return Some((opcode, payload));
            }
            let mut chunk = [0u8; 4096];
            let n = self.stream.read(&mut chunk).await.ok()?;
            if n == 0 {
                return None;
            }
            self.buffer.extend_from_slice(&chunk[..n]);
        }
    }

    /// Receive the next JSON text frame within `timeout` (answering pings).
    pub async fn recv_json(&mut self, timeout: Duration) -> Option<Value> {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            let (opcode, payload) = tokio::time::timeout(remaining, self.read_frame())
                .await
                .ok()??;
            match opcode {
                0x1 => {
                    let text = String::from_utf8(payload).ok()?;
                    return serde_json::from_str(&text).ok();
                }
                0x9 => {
                    let pong = encode_client_frame(0xA, &payload);
                    let _ = self.stream.write_all(&pong).await;
                }
                0x8 => return None,
                _ => {}
            }
        }
    }

    /// Receive frames until `predicate` matches or the timeout elapses.
    pub async fn recv_until(
        &mut self,
        timeout: Duration,
        predicate: impl Fn(&Value) -> bool,
    ) -> Option<Value> {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            let frame = self.recv_json(remaining).await?;
            if predicate(&frame) {
                return Some(frame);
            }
        }
    }

    /// Receive an event frame of `kind` (skipping other frames).
    pub async fn recv_event(&mut self, kind: &str, timeout: Duration) -> Option<Value> {
        self.recv_until(timeout, |frame| {
            frame["type"] == "event" && frame["event"]["kind"] == kind
        })
        .await
    }

    /// Receive a frame of `frame_type`, skipping other frames.
    pub async fn recv_type(&mut self, frame_type: &str, timeout: Duration) -> Option<Value> {
        self.recv_until(timeout, |frame| frame["type"] == frame_type)
            .await
    }

    /// Ping/pong round trip; also synchronizes broker registration.
    pub async fn ready(&mut self) {
        self.send_json(&serde_json::json!({ "type": "ping", "id": "ready" }))
            .await;
        let pong = self
            .recv_type("pong", Duration::from_secs(2))
            .await
            .expect("pong");
        assert_eq!(pong["id"], "ready");
    }

    /// Subscribe to a session from `after`; returns replay events + `log_sync`.
    pub async fn subscribe(&mut self, session_id: &str, after: u64) -> Vec<Value> {
        self.send_json(&serde_json::json!({
            "type": "subscribe",
            "session_id": session_id,
            "after": after,
        }))
        .await;
        let subscribed = self
            .recv_type("subscribed", Duration::from_secs(2))
            .await
            .expect("subscribed frame");
        assert_eq!(subscribed["session_id"], session_id);
        let mut events = Vec::new();
        loop {
            let frame = self
                .recv_json(Duration::from_secs(2))
                .await
                .expect("event frame");
            if frame["type"] != "event" {
                continue;
            }
            let event = frame["event"].clone();
            let sync = event["kind"] == "log_sync";
            events.push(event);
            if sync {
                return events;
            }
        }
    }
}

fn encode_client_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x80 | opcode);
    let len = payload.len();
    if len < 126 {
        frame.push(0x80 | len as u8);
    } else if len <= u16::MAX as usize {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mask = [0x12u8, 0x34, 0x56, 0x78];
    frame.extend_from_slice(&mask);
    for (index, byte) in payload.iter().enumerate() {
        frame.push(byte ^ mask[index % 4]);
    }
    frame
}

/// Returns `(opcode, payload, consumed_bytes)` when a full frame is buffered.
fn decode_frame(buffer: &[u8]) -> Option<(u8, Vec<u8>, usize)> {
    if buffer.len() < 2 {
        return None;
    }
    let opcode = buffer[0] & 0x0f;
    let masked = buffer[1] & 0x80 != 0;
    let mut length = (buffer[1] & 0x7f) as usize;
    let mut offset = 2;
    if length == 126 {
        if buffer.len() < 4 {
            return None;
        }
        length = u16::from_be_bytes([buffer[2], buffer[3]]) as usize;
        offset = 4;
    } else if length == 127 {
        if buffer.len() < 10 {
            return None;
        }
        length = u64::from_be_bytes([
            buffer[2], buffer[3], buffer[4], buffer[5], buffer[6], buffer[7], buffer[8], buffer[9],
        ]) as usize;
        offset = 10;
    }
    let mask_len = if masked { 4 } else { 0 };
    if buffer.len() < offset + mask_len + length {
        return None;
    }
    let payload = if masked {
        let mask = &buffer[offset..offset + 4];
        buffer[offset + 4..offset + 4 + length]
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index % 4])
            .collect()
    } else {
        buffer[offset..offset + length].to_vec()
    };
    Some((opcode, payload, offset + mask_len + length))
}
