//! MCP transports: JSON-RPC over stdio (child process) and in-process.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, oneshot};

use crate::protocol::{JsonRpcMessage, McpError, RpcError};

/// Maximum bytes in one MCP stdio line/message (unbounded lines from a
/// malicious server would otherwise exhaust memory).
const MAX_MCP_LINE_BYTES: usize = 32 * 1024 * 1024;

/// Read one `\n`-terminated line with a hard byte cap; returns `Ok(0)` at EOF.
async fn read_line_bounded<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
    buf: &mut Vec<u8>,
) -> std::io::Result<usize> {
    buf.clear();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok(buf.len());
        }
        let (take, done) = match available.iter().position(|b| *b == b'\n') {
            Some(pos) => (pos + 1, true),
            None => (available.len(), false),
        };
        if buf.len().saturating_add(take) > MAX_MCP_LINE_BYTES {
            reader.consume(take);
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "MCP stdio line exceeds size limit",
            ));
        }
        buf.extend_from_slice(&available[..take]);
        reader.consume(take);
        if done {
            return Ok(buf.len());
        }
    }
}

/// Transport abstraction: one request/response channel to an MCP server.
#[async_trait]
pub trait Transport: Send + Sync {
    async fn request(&self, method: &str, params: Value, timeout_ms: u64) -> crate::Result<Value>;
    async fn notify(&self, method: &str, params: Value) -> crate::Result<()>;
    async fn close(&self) -> crate::Result<()>;
    /// Recent stderr tail (stdio only).
    fn stderr_tail(&self) -> String {
        String::new()
    }

    /// Drain server notifications/requests received since the last call.
    fn drain_notifications(&self) -> Vec<JsonRpcMessage> {
        Vec::new()
    }
}

type PendingMap = HashMap<u64, oneshot::Sender<crate::Result<Value>>>;

/// Build the effective child environment: a minimal inherited set unless
/// `inherit_env`, then the configured `env` overrides on top. The policy layer
/// resolves the command against this same PATH.
pub fn child_env(
    inherit_env: bool,
    env: &std::collections::BTreeMap<String, String>,
) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    if inherit_env {
        for (k, v) in std::env::vars() {
            out.insert(k, v);
        }
    } else {
        for key in ["PATH", "HOME", "TMPDIR", "TERM", "LANG"] {
            if let Ok(v) = std::env::var(key) {
                out.insert(key.to_string(), v);
            }
        }
    }
    for (k, v) in env {
        out.insert(k.clone(), v.clone());
    }
    out
}

/// JSON-RPC over a child process's stdin/stdout (newline-delimited).
pub struct StdioTransport {
    stdin: Mutex<tokio::process::ChildStdin>,
    pending: Arc<Mutex<PendingMap>>,
    next_id: AtomicU64,
    child: Mutex<Option<Child>>,
    stderr_tail: Arc<std::sync::Mutex<String>>,
    notifications: Arc<std::sync::Mutex<Vec<JsonRpcMessage>>>,
}

impl StdioTransport {
    /// Spawn `command args...` with a sanitized env. `command` must already be
    /// resolved to an absolute path by the policy layer; `env` is the final
    /// child environment built by [`child_env`].
    pub async fn start(
        command: &std::path::Path,
        args: &[String],
        env: &std::collections::BTreeMap<String, String>,
        cwd: Option<&std::path::Path>,
    ) -> crate::Result<Arc<Self>> {
        let mut cmd = Command::new(command);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        cmd.env_clear();
        for (k, v) in env {
            cmd.env(k, v);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| McpError::Protocol(format!("spawn {}: {e}", command.display())))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| McpError::Protocol("no stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| McpError::Protocol("no stdout".into()))?;
        let stderr = child.stderr.take();
        let pending: Arc<Mutex<PendingMap>> = Arc::new(Mutex::new(HashMap::new()));
        let tail = Arc::new(std::sync::Mutex::new(String::new()));
        let notifications = Arc::new(std::sync::Mutex::new(Vec::new()));

        // Reader task: dispatch responses to waiters, keep notifications.
        let pending_r = pending.clone();
        let notif_r = notifications.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                match read_line_bounded(&mut reader, &mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let line = String::from_utf8_lossy(&buf);
                let Ok(msg) = serde_json::from_str::<JsonRpcMessage>(line.trim_end()) else {
                    continue;
                };
                if msg.is_response() {
                    let id = msg.id.as_ref().and_then(|v| v.as_u64()).unwrap_or(0);
                    let waiter = pending_r.lock().await.remove(&id);
                    if let Some(tx) = waiter {
                        let res = match msg.error {
                            Some(RpcError { code, message, .. }) => {
                                Err(McpError::Rpc { code, message })
                            }
                            None => Ok(msg.result.unwrap_or(Value::Null)),
                        };
                        let _ = tx.send(res);
                    }
                } else if let Ok(mut q) = notif_r.lock() {
                    q.push(msg);
                    if q.len() > 256 {
                        q.remove(0);
                    }
                }
            }
            // stdout closed → fail all waiters.
            for (_, tx) in pending_r.lock().await.drain() {
                let _ = tx.send(Err(McpError::Closed));
            }
        });

        // Stderr ring (last 8 KiB).
        if let Some(stderr) = stderr {
            let tail_w = tail.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr);
                let mut buf = Vec::new();
                loop {
                    match read_line_bounded(&mut reader, &mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                    let line = String::from_utf8_lossy(&buf);
                    let line = line.trim_end();
                    if let Ok(mut t) = tail_w.lock() {
                        t.push_str(line);
                        t.push('\n');
                        if t.len() > 8192 {
                            let cut = t.len() - 8192;
                            let mut idx = cut;
                            while !t.is_char_boundary(idx) {
                                idx += 1;
                            }
                            t.drain(..idx);
                        }
                    }
                }
            });
        }

        Ok(Arc::new(Self {
            stdin: Mutex::new(stdin),
            pending,
            next_id: AtomicU64::new(1),
            child: Mutex::new(Some(child)),
            stderr_tail: tail,
            notifications,
        }))
    }

    /// Drain and return queued server notifications.
    pub fn drain_notifications(&self) -> Vec<JsonRpcMessage> {
        self.notifications
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default()
    }

    async fn write_line(&self, msg: &JsonRpcMessage) -> crate::Result<()> {
        let mut line = serde_json::to_string(msg)?;
        line.push('\n');
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(line.as_bytes()).await?;
        stdin.flush().await?;
        Ok(())
    }
}

#[async_trait]
impl Transport for StdioTransport {
    async fn request(&self, method: &str, params: Value, timeout_ms: u64) -> crate::Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        self.write_line(&JsonRpcMessage::request(id, method, params))
            .await?;
        match tokio::time::timeout(Duration::from_millis(timeout_ms.max(1)), rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(McpError::Closed),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                Err(McpError::Timeout(timeout_ms))
            }
        }
    }

    async fn notify(&self, method: &str, params: Value) -> crate::Result<()> {
        self.write_line(&JsonRpcMessage::notification(method, params))
            .await
    }

    async fn close(&self) -> crate::Result<()> {
        if let Some(mut child) = self.child.lock().await.take() {
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
        }
        Ok(())
    }

    fn stderr_tail(&self) -> String {
        self.stderr_tail
            .lock()
            .map(|t| t.clone())
            .unwrap_or_default()
    }

    fn drain_notifications(&self) -> Vec<JsonRpcMessage> {
        StdioTransport::drain_notifications(self)
    }
}

/// In-process handler for an embedded MCP server (e.g. tools exposed via SDK).
#[async_trait]
pub trait InProcessHandler: Send + Sync {
    async fn request(&self, method: &str, params: Value) -> crate::Result<Value>;
}

/// Transport over an in-process handler (no process, no sockets).
pub struct InProcessTransport {
    handler: Arc<dyn InProcessHandler>,
}

impl InProcessTransport {
    pub fn new(handler: Arc<dyn InProcessHandler>) -> Arc<Self> {
        Arc::new(Self { handler })
    }
}

#[async_trait]
impl Transport for InProcessTransport {
    async fn request(&self, method: &str, params: Value, timeout_ms: u64) -> crate::Result<Value> {
        match tokio::time::timeout(
            Duration::from_millis(timeout_ms.max(1)),
            self.handler.request(method, params),
        )
        .await
        {
            Ok(r) => r,
            Err(_) => Err(McpError::Timeout(timeout_ms)),
        }
    }

    async fn notify(&self, _method: &str, _params: Value) -> crate::Result<()> {
        Ok(())
    }

    async fn close(&self) -> crate::Result<()> {
        Ok(())
    }
}
