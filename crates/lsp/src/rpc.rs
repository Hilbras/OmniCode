//! JSON-RPC transport over a child process's stdio: writer/reader/stderr
//! threads, pending requests, diagnostics store and close handling.

use std::collections::HashMap;
use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::LspError;
use crate::protocol::{encode_message, read_message};
use crate::rpc_dispatch::{DiagStore, drain_pending, fail_all, handle_message};
use crate::servers::ServerConfig;

type PendingMap = HashMap<i64, Sender<Result<Value, LspError>>>;

pub(crate) struct RpcTransport {
    stdin: Mutex<Option<Sender<Vec<u8>>>>,
    pending: Arc<Mutex<PendingMap>>,
    next_id: AtomicI64,
    child: Mutex<Option<Child>>,
    stderr_tail: Arc<Mutex<String>>,
    diagnostics: Arc<(Mutex<DiagStore>, Condvar)>,
    closed: Arc<AtomicBool>,
    reader: Mutex<Option<JoinHandle<()>>>,
    writer: Mutex<Option<JoinHandle<()>>>,
    stderr_reader: Mutex<Option<JoinHandle<()>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn trim_tail(text: &str) -> String {
    let mut tail: String = text
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string();
    if tail.chars().count() > 240 {
        tail = tail
            .chars()
            .rev()
            .take(240)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
    }
    tail
}

impl RpcTransport {
    pub(crate) fn spawn(config: &ServerConfig, root: &Path) -> Result<Self, LspError> {
        let mut command = Command::new(&config.command);
        command
            .args(&config.args)
            .envs(&config.env)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| {
            let reason = if error.kind() == std::io::ErrorKind::NotFound {
                "command not found on PATH".to_string()
            } else {
                error.to_string()
            };
            LspError::Unavailable {
                command: config.command.clone(),
                reason,
            }
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| LspError::Protocol("child has no stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| LspError::Protocol("child has no stdout".into()))?;
        let stderr = child.stderr.take();
        let (stdin_tx, stdin_rx) = mpsc::channel::<Vec<u8>>();
        let pending: Arc<Mutex<PendingMap>> = Arc::new(Mutex::new(HashMap::new()));
        let diagnostics: Arc<(Mutex<DiagStore>, Condvar)> =
            Arc::new((Mutex::new(DiagStore::default()), Condvar::new()));
        let closed = Arc::new(AtomicBool::new(false));
        let stderr_tail = Arc::new(Mutex::new(String::new()));

        let writer = {
            let closed = closed.clone();
            let pending = pending.clone();
            let diagnostics = diagnostics.clone();
            let stderr_tail = stderr_tail.clone();
            thread::spawn(move || {
                let mut stdin = stdin;
                while let Ok(bytes) = stdin_rx.recv() {
                    if stdin.write_all(&bytes).is_err() || stdin.flush().is_err() {
                        let detail = trim_tail(&lock(&stderr_tail).clone());
                        fail_all(&pending, &diagnostics, &closed, detail);
                        break;
                    }
                }
            })
        };
        let reader = {
            let pending = pending.clone();
            let diagnostics = diagnostics.clone();
            let closed = closed.clone();
            let stderr_tail = stderr_tail.clone();
            let writer_tx = stdin_tx.clone();
            thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    match read_message(&mut reader) {
                        Ok(Some(message)) => {
                            handle_message(&message, &pending, &diagnostics, &writer_tx);
                        }
                        Ok(None) => break,
                        Err(error) => {
                            let detail =
                                format!("{}; {}", error, trim_tail(&lock(&stderr_tail).clone()));
                            fail_all(&pending, &diagnostics, &closed, detail);
                            return;
                        }
                    }
                }
                let detail = trim_tail(&lock(&stderr_tail).clone());
                fail_all(&pending, &diagnostics, &closed, detail);
            })
        };
        let stderr_reader = stderr.map(|stderr| {
            let tail = stderr_tail.clone();
            thread::spawn(move || {
                let mut reader = BufReader::new(stderr);
                let mut buf = [0u8; 512];
                while let Ok(n) = reader.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let chunk = String::from_utf8_lossy(&buf[..n]);
                    let mut tail = lock(&tail);
                    tail.push_str(&chunk);
                    if tail.len() > 8192 {
                        let cut = tail.len() - 8192;
                        let mut idx = cut;
                        while idx < tail.len() && !tail.is_char_boundary(idx) {
                            idx += 1;
                        }
                        tail.drain(..idx);
                    }
                }
            })
        });
        Ok(Self {
            stdin: Mutex::new(Some(stdin_tx)),
            pending,
            next_id: AtomicI64::new(1),
            child: Mutex::new(Some(child)),
            stderr_tail,
            diagnostics,
            closed,
            reader: Mutex::new(Some(reader)),
            writer: Mutex::new(Some(writer)),
            stderr_reader: Mutex::new(stderr_reader),
        })
    }

    fn closed_error(&self) -> LspError {
        let detail = trim_tail(&lock(&self.stderr_tail).clone());
        LspError::Closed { detail }
    }

    fn send_value(&self, value: &Value) -> Result<(), LspError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(self.closed_error());
        }
        let bytes = encode_message(value)?;
        let guard = lock(&self.stdin);
        let Some(sender) = guard.as_ref() else {
            return Err(self.closed_error());
        };
        sender.send(bytes).map_err(|_| self.closed_error())
    }

    pub(crate) fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, LspError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(self.closed_error());
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (sender, receiver) = mpsc::channel();
        lock(&self.pending).insert(id, sender);
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if let Err(error) = self.send_value(&message) {
            lock(&self.pending).remove(&id);
            return Err(error);
        }
        match receiver.recv_timeout(timeout) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => {
                lock(&self.pending).remove(&id);
                let _ = self.notify("$/cancelRequest", json!({"id": id}));
                Err(LspError::Timeout {
                    method: method.to_string(),
                    timeout_ms: timeout.as_millis() as u64,
                })
            }
            Err(RecvTimeoutError::Disconnected) => {
                lock(&self.pending).remove(&id);
                Err(self.closed_error())
            }
        }
    }

    pub(crate) fn notify(&self, method: &str, params: Value) -> Result<(), LspError> {
        self.send_value(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    pub(crate) fn diagnostic_generation(&self, uri: &str) -> u64 {
        let (store, _) = &*self.diagnostics;
        lock(store)
            .entries
            .get(uri)
            .map(|entry| entry.generation)
            .unwrap_or(0)
    }

    pub(crate) fn has_diagnostics(&self, uri: &str) -> bool {
        let (store, _) = &*self.diagnostics;
        lock(store).entries.contains_key(uri)
    }

    pub(crate) fn latest_diagnostics(&self, uri: &str) -> Vec<Value> {
        let (store, _) = &*self.diagnostics;
        lock(store)
            .entries
            .get(uri)
            .map(|entry| entry.diagnostics.clone())
            .unwrap_or_default()
    }

    pub(crate) fn wait_diagnostics(
        &self,
        uri: &str,
        base: u64,
        timeout: Duration,
    ) -> Result<Vec<Value>, LspError> {
        let (store, condvar) = &*self.diagnostics;
        let deadline = Instant::now() + timeout;
        let mut guard = lock(store);
        loop {
            if let Some(entry) = guard.entries.get(uri)
                && entry.generation > base
            {
                return Ok(entry.diagnostics.clone());
            }
            if self.closed.load(Ordering::SeqCst) {
                return Err(self.closed_error());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(guard
                    .entries
                    .get(uri)
                    .map(|entry| entry.diagnostics.clone())
                    .unwrap_or_default());
            }
            let (next, _) = condvar
                .wait_timeout(guard, remaining)
                .unwrap_or_else(|poison| poison.into_inner());
            guard = next;
        }
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub(crate) fn closed_error_detail(&self) -> LspError {
        self.closed_error()
    }

    pub(crate) fn kill(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Some(mut child) = lock(&self.child).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        lock(&self.stdin).take();
        let detail = trim_tail(&lock(&self.stderr_tail).clone());
        drain_pending(&self.pending, &self.diagnostics, detail);
        for slot in [&self.writer, &self.reader, &self.stderr_reader] {
            if let Some(handle) = lock(slot).take() {
                let _ = handle.join();
            }
        }
    }

    pub(crate) fn has_child(&self) -> bool {
        lock(&self.child).is_some()
    }

    /// Give a server that received `exit` a short grace period to terminate on
    /// its own before the child is killed.
    pub(crate) fn wait_exit(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        loop {
            {
                let mut child = lock(&self.child);
                let Some(process) = child.as_mut() else {
                    return;
                };
                match process.try_wait() {
                    Ok(Some(_)) => {
                        *child = None;
                        return;
                    }
                    Ok(None) => {}
                    Err(_) => return,
                }
            }
            if Instant::now() >= deadline {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for RpcTransport {
    fn drop(&mut self) {
        self.kill();
    }
}
