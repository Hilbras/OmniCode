//! Shared state for the legacy MCP SSE transport (reader task ↔ requests).
//! Kept in its own file to respect the 400-line rule.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio::sync::{Notify, oneshot};

use crate::protocol::{JsonRpcMessage, McpError};

pub(crate) struct SseShared {
    pub(crate) endpoint: Mutex<Option<String>>,
    pub(crate) pending: Mutex<HashMap<u64, oneshot::Sender<crate::Result<Value>>>>,
    pub(crate) notifications: Mutex<Vec<JsonRpcMessage>>,
    pub(crate) closed: AtomicBool,
    pub(crate) close_notify: Notify,
    pub(crate) last_event_id: Mutex<Option<String>>,
    pub(crate) startup: Mutex<Option<oneshot::Sender<crate::Result<()>>>>,
}

impl SseShared {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            endpoint: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            notifications: Mutex::new(Vec::new()),
            closed: AtomicBool::new(false),
            close_notify: Notify::new(),
            last_event_id: Mutex::new(None),
            startup: Mutex::new(None),
        })
    }

    pub(crate) fn complete_startup(&self, result: crate::Result<()>) {
        if let Ok(mut slot) = self.startup.lock()
            && let Some(sender) = slot.take()
        {
            let _ = sender.send(result);
        }
    }

    pub(crate) fn dispatch_rpc(&self, value: Value) {
        let Ok(message) = serde_json::from_value::<JsonRpcMessage>(value) else {
            return;
        };
        if message.is_response() {
            if let Some(id) = message.id.as_ref().and_then(Value::as_u64) {
                let waiter = self.pending.lock().ok().and_then(|mut map| map.remove(&id));
                if let Some(sender) = waiter {
                    let result = match message.error {
                        Some(error) => Err(McpError::Rpc {
                            code: error.code,
                            message: error.message,
                        }),
                        None => Ok(message.result.unwrap_or(Value::Null)),
                    };
                    let _ = sender.send(result);
                }
            }
            return;
        }
        if let Ok(mut queue) = self.notifications.lock() {
            queue.push(message);
            if queue.len() > 256 {
                queue.remove(0);
            }
        }
    }

    pub(crate) fn fail_pending(&self) {
        if let Ok(mut map) = self.pending.lock() {
            for (_, sender) in map.drain() {
                let _ = sender.send(Err(McpError::Closed));
            }
        }
    }
}
