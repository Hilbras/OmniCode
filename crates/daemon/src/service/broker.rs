//! Approval/question broker state: interactive connection registry, pending
//! request views and one-encode broadcast over each connection's control path.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use omnicode_sdk::approvals::{ApprovalResponse, QuestionAnswer, QuestionItem};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

use crate::auth::{ClientIdentity, Grant};
use crate::contract::ServerFrame;
use crate::error::{ApiError, ApiErrorCode};

/// Default approval/question wait before denying/dismissing.
pub const DEFAULT_APPROVAL_TIMEOUT_MS: u64 = 300_000;
const RESOLVED_HISTORY_CAP: usize = 512;

/// Public view of a pending approval broadcast to clients.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalView {
    pub id: String,
    pub session_id: String,
    pub tool_call_id: String,
    pub tool_name: String,
    pub action: String,
    pub args: Value,
    pub requested_at_ms: u64,
    pub expires_at_ms: u64,
}

/// Public view of a pending question broadcast to clients.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QuestionView {
    pub id: String,
    pub session_id: String,
    pub tool_call_id: String,
    pub questions: Vec<QuestionItem>,
    pub requested_at_ms: u64,
    pub expires_at_ms: u64,
}

/// Why a response to a pending request was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RespondError {
    NotFound,
    Conflict,
}

impl RespondError {
    pub fn into_api(self, what: &str) -> ApiError {
        match self {
            RespondError::NotFound => ApiError::new(
                ApiErrorCode::NotFound,
                format!("no pending {what} with that id"),
            ),
            RespondError::Conflict => ApiError::new(
                ApiErrorCode::Conflict,
                format!("{what} was already resolved by another client"),
            ),
        }
    }
}

pub(crate) struct Connection {
    pub(crate) id: u64,
    pub(crate) grant: Grant,
    pub(crate) _identity: ClientIdentity,
    /// Control path for server → client requests; never shares event-queue
    /// capacity, so an approval is never dropped behind a burst of events.
    pub(crate) tx: UnboundedSender<Arc<str>>,
}

pub(crate) struct PendingApproval {
    pub(crate) view: ApprovalView,
    pub(crate) reply: std::sync::mpsc::SyncSender<ApprovalResponse>,
}

pub(crate) struct PendingQuestion {
    pub(crate) view: QuestionView,
    pub(crate) reply: std::sync::mpsc::SyncSender<QuestionAnswer>,
}

pub(crate) struct Inner {
    pub(crate) connections: Mutex<Vec<Connection>>,
    pub(crate) approvals: Mutex<HashMap<String, PendingApproval>>,
    pub(crate) questions: Mutex<HashMap<String, PendingQuestion>>,
    pub(crate) resolved: Mutex<Vec<String>>,
    pub(crate) next_id: AtomicU64,
    pub(crate) next_conn: AtomicU64,
    pub(crate) timeout_ms: u64,
}

/// Clonable approval/question broker shared by the session service and routes.
#[derive(Clone)]
pub struct Broker {
    pub(crate) inner: Arc<Inner>,
}

impl Broker {
    pub fn new(timeout_ms: u64) -> Self {
        Self {
            inner: Arc::new(Inner {
                connections: Mutex::new(Vec::new()),
                approvals: Mutex::new(HashMap::new()),
                questions: Mutex::new(HashMap::new()),
                resolved: Mutex::new(Vec::new()),
                next_id: AtomicU64::new(1),
                next_conn: AtomicU64::new(1),
                timeout_ms: timeout_ms.max(1),
            }),
        }
    }

    pub fn timeout_ms(&self) -> u64 {
        self.inner.timeout_ms
    }

    pub(crate) fn new_id(&self, prefix: &str) -> String {
        if let Ok(token) = crate::auth::generate_token()
            && token.len() >= 16
        {
            return format!("{prefix}-{}", &token[..16]);
        }
        let n = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}-{n}")
    }

    /// Register a WebSocket connection for interactive broadcasts.
    pub fn register(
        &self,
        grant: Grant,
        identity: ClientIdentity,
        tx: UnboundedSender<Arc<str>>,
    ) -> u64 {
        let id = self.inner.next_conn.fetch_add(1, Ordering::Relaxed);
        self.inner
            .connections
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Connection {
                id,
                grant,
                _identity: identity,
                tx,
            });
        id
    }

    pub fn unregister(&self, conn_id: u64) {
        self.inner
            .connections
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|connection| connection.id != conn_id);
    }

    pub(crate) fn has_interactive(&self) -> bool {
        self.inner
            .connections
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|connection| connection.grant.at_least(Grant::Interactive))
    }

    /// Encode `frame` once and deliver the shared text to every interactive
    /// connection; a closed connection is dropped from the registry.
    pub(crate) fn broadcast_interactive(&self, frame: &ServerFrame) -> usize {
        let text: Arc<str> = Arc::from(frame.to_text());
        let mut connections = self
            .inner
            .connections
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut delivered = 0;
        connections.retain(|connection| {
            if !connection.grant.at_least(Grant::Interactive) {
                return true;
            }
            match connection.tx.send(text.clone()) {
                Ok(()) => {
                    delivered += 1;
                    true
                }
                Err(_) => false,
            }
        });
        delivered
    }

    pub(crate) fn remember_resolved(&self, id: &str) {
        let mut resolved = self
            .inner
            .resolved
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        resolved.push(id.to_string());
        if resolved.len() > RESOLVED_HISTORY_CAP {
            let excess = resolved.len() - RESOLVED_HISTORY_CAP;
            resolved.drain(0..excess);
        }
    }

    pub(crate) fn was_resolved(&self, id: &str) -> bool {
        self.inner
            .resolved
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|existing| existing == id)
    }

    /// Live interactive WebSocket connections (registered, not yet dropped).
    pub fn connection_count(&self) -> usize {
        self.inner
            .connections
            .lock()
            .map(|connections| connections.len())
            .unwrap_or(0)
    }

    pub fn pending_approvals(&self) -> Vec<ApprovalView> {
        let mut views: Vec<ApprovalView> = self
            .inner
            .approvals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|pending| pending.view.clone())
            .collect();
        views.sort_by(|a, b| {
            a.requested_at_ms
                .cmp(&b.requested_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        views
    }

    pub fn pending_questions(&self) -> Vec<QuestionView> {
        let mut views: Vec<QuestionView> = self
            .inner
            .questions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|pending| pending.view.clone())
            .collect();
        views.sort_by(|a, b| {
            a.requested_at_ms
                .cmp(&b.requested_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        views
    }
}

/// Convert a `{question: answer}` JSON object into typed answers.
pub fn parse_answers(value: &Value) -> Result<BTreeMap<String, String>, String> {
    let Some(object) = value.as_object() else {
        return Err("answers must be a JSON object".to_string());
    };
    let mut answers = BTreeMap::new();
    for (question, answer) in object {
        let Some(text) = answer.as_str() else {
            return Err(format!("answer for '{question}' must be a string"));
        };
        answers.insert(question.clone(), text.to_string());
    }
    Ok(answers)
}
