//! Inbound JSON-RPC dispatch and pending-waiter failure for the stdio transport.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use serde_json::{Value, json};

use crate::LspError;
use crate::protocol::encode_message;

type PendingMap = HashMap<i64, Sender<Result<Value, LspError>>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

pub(crate) struct DiagEntry {
    pub(crate) generation: u64,
    pub(crate) diagnostics: Vec<Value>,
}

#[derive(Default)]
pub(crate) struct DiagStore {
    pub(crate) entries: HashMap<String, DiagEntry>,
}

pub(crate) fn fail_all(
    pending: &Arc<Mutex<PendingMap>>,
    diagnostics: &Arc<(Mutex<DiagStore>, Condvar)>,
    closed: &Arc<AtomicBool>,
    detail: String,
) {
    closed.store(true, Ordering::SeqCst);
    drain_pending(pending, diagnostics, detail);
}

pub(crate) fn drain_pending(
    pending: &Arc<Mutex<PendingMap>>,
    diagnostics: &Arc<(Mutex<DiagStore>, Condvar)>,
    detail: String,
) {
    let waiters: Vec<Sender<Result<Value, LspError>>> =
        lock(pending).drain().map(|(_, sender)| sender).collect();
    for sender in waiters {
        let _ = sender.send(Err(LspError::Closed {
            detail: detail.clone(),
        }));
    }
    let (_, condvar) = &**diagnostics;
    condvar.notify_all();
}

pub(crate) fn handle_message(
    message: &Value,
    pending: &Arc<Mutex<PendingMap>>,
    diagnostics: &Arc<(Mutex<DiagStore>, Condvar)>,
    writer: &Sender<Vec<u8>>,
) {
    let method = message.get("method").and_then(Value::as_str);
    let id = message.get("id");
    if let Some(method) = method {
        if method == "textDocument/publishDiagnostics" {
            if let Some(params) = message.get("params") {
                let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
                let list = params
                    .get("diagnostics")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if !uri.is_empty() {
                    let (store, condvar) = &**diagnostics;
                    let mut store = lock(store);
                    let entry = store.entries.entry(uri.to_string()).or_insert(DiagEntry {
                        generation: 0,
                        diagnostics: Vec::new(),
                    });
                    entry.generation += 1;
                    entry.diagnostics = list;
                    condvar.notify_all();
                }
            }
            return;
        }
        if let Some(id) = id {
            let result = if method == "workspace/configuration" {
                let count = message
                    .get("params")
                    .and_then(|params| params.get("items"))
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0);
                Value::Array(vec![Value::Null; count])
            } else {
                Value::Null
            };
            let response = json!({"jsonrpc": "2.0", "id": id, "result": result});
            if let Ok(bytes) = encode_message(&response) {
                let _ = writer.send(bytes);
            }
        }
        return;
    }
    if let Some(id) = id.and_then(Value::as_i64) {
        let waiter = lock(pending).remove(&id);
        if let Some(sender) = waiter {
            let result = if let Some(error) = message.get("error") {
                Err(LspError::Rpc {
                    code: error.get("code").and_then(Value::as_i64).unwrap_or(-32603),
                    message: error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown server error")
                        .to_string(),
                })
            } else {
                Ok(message.get("result").cloned().unwrap_or(Value::Null))
            };
            let _ = sender.send(result);
        }
    }
}
