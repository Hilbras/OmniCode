//! Session actions: writer leases, prompt workers, steer/cancel/queue and
//! single-use WebSocket tickets.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use omnicode_sdk::events::SdkEvent;
use omnicode_sdk::session::{InboxDraft, Turn};
use serde_json::{Value, json};

use crate::auth::AuthContext;
use crate::error::{ApiError, ApiErrorCode};
use crate::service::sessions::{SessionRuntime, SessionService, WsTicket};
use crate::state::now_ms;

pub const WS_TICKET_TTL_MS: u64 = 30_000;
pub const WRITER_LEASE_TTL_MS: u64 = 30_000;
const MAX_ITEM_ID_CHARS: usize = 128;

/// Exclusive writer lease for one session, bound to a client id.
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct WriterLease {
    pub lease_id: String,
    pub client_id: String,
    pub expires_at_ms: u64,
}

/// Result of `start_prompt`.
pub enum PromptResult {
    Accepted,
    Turn(Turn),
}

impl SessionService {
    pub fn acquire_lease(
        &self,
        runtime: &SessionRuntime,
        auth: &AuthContext,
    ) -> Result<WriterLease, ApiError> {
        let now = now_ms().max(0) as u64;
        let client = &auth.identity.client_id;
        let mut slot = runtime.lease.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(lease) = slot.as_ref()
            && lease.expires_at_ms > now
        {
            if &lease.client_id != client {
                return Err(ApiError::new(
                    ApiErrorCode::SessionBusy,
                    format!(
                        "session writer lease is held by client '{}'",
                        lease.client_id
                    ),
                ));
            }
            let refreshed = WriterLease {
                lease_id: lease.lease_id.clone(),
                client_id: lease.client_id.clone(),
                expires_at_ms: now + WRITER_LEASE_TTL_MS,
            };
            *slot = Some(refreshed.clone());
            return Ok(refreshed);
        }
        let token = crate::auth::generate_token()
            .map_err(|error| ApiError::new(ApiErrorCode::Internal, error))?;
        let lease = WriterLease {
            lease_id: format!("l-{}", &token[..16]),
            client_id: client.clone(),
            expires_at_ms: now + WRITER_LEASE_TTL_MS,
        };
        *slot = Some(lease.clone());
        Ok(lease)
    }

    pub fn release_lease(
        &self,
        runtime: &SessionRuntime,
        auth: &AuthContext,
    ) -> Result<bool, ApiError> {
        let now = now_ms().max(0) as u64;
        let mut slot = runtime.lease.lock().unwrap_or_else(|e| e.into_inner());
        let Some(lease) = slot.as_ref() else {
            return Ok(false);
        };
        if lease.expires_at_ms <= now {
            *slot = None;
            return Ok(false);
        }
        if lease.client_id != auth.identity.client_id {
            return Err(ApiError::new(
                ApiErrorCode::Conflict,
                format!("lease is held by client '{}'", lease.client_id),
            ));
        }
        *slot = None;
        Ok(true)
    }

    fn check_writer(&self, runtime: &SessionRuntime, auth: &AuthContext) -> Result<(), ApiError> {
        let now = now_ms().max(0) as u64;
        let mut slot = runtime.lease.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(lease) = slot.as_ref() {
            if lease.expires_at_ms <= now {
                *slot = None;
            } else if lease.client_id != auth.identity.client_id {
                return Err(ApiError::new(
                    ApiErrorCode::SessionBusy,
                    format!(
                        "session writer lease is held by client '{}'",
                        lease.client_id
                    ),
                ));
            }
        }
        Ok(())
    }

    /// Start a prompt turn in a worker thread; optionally await its result.
    pub async fn start_prompt(
        &self,
        runtime: Arc<SessionRuntime>,
        auth: &AuthContext,
        text: String,
        wait: bool,
    ) -> Result<PromptResult, ApiError> {
        if text.trim().is_empty() {
            return Err(ApiError::new(
                ApiErrorCode::InvalidRequest,
                "prompt text must not be empty",
            ));
        }
        self.check_writer(&runtime, auth)?;
        if runtime.active_prompt.swap(true, Ordering::SeqCst) {
            return Err(ApiError::new(
                ApiErrorCode::SessionBusy,
                "a prompt is already running for this session",
            ));
        }
        let handle = runtime.handle.clone();
        let worker_runtime = runtime.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = handle.prompt(&text);
            worker_runtime.active_prompt.store(false, Ordering::SeqCst);
            let _ = tx.send(result);
        });
        if !wait {
            return Ok(PromptResult::Accepted);
        }
        let result = tokio::task::spawn_blocking(move || rx.recv())
            .await
            .map_err(|error| ApiError::new(ApiErrorCode::Internal, error.to_string()))?
            .map_err(|_| {
                ApiError::new(
                    ApiErrorCode::Internal,
                    "prompt worker ended without a result",
                )
            })?;
        result
            .map(PromptResult::Turn)
            .map_err(crate::service::map_sdk_error)
    }

    pub fn steer(&self, runtime: &SessionRuntime, text: &str) -> Result<SdkEvent, ApiError> {
        if text.trim().is_empty() {
            return Err(ApiError::new(
                ApiErrorCode::InvalidRequest,
                "steer text must not be empty",
            ));
        }
        runtime
            .handle
            .steer(text)
            .map_err(crate::service::map_sdk_error)
    }

    pub fn cancel(&self, runtime: &SessionRuntime) -> Result<SdkEvent, ApiError> {
        runtime
            .handle
            .cancel()
            .map_err(crate::service::map_sdk_error)
    }

    pub fn queue(
        &self,
        runtime: &SessionRuntime,
        text: &str,
        item_id: Option<String>,
    ) -> Result<Value, ApiError> {
        if text.trim().is_empty() {
            return Err(ApiError::new(
                ApiErrorCode::InvalidRequest,
                "queue text must not be empty",
            ));
        }
        let item_id = match item_id {
            Some(item_id) => {
                validate_item_id(&item_id)?;
                item_id
            }
            None => new_item_id()?,
        };
        let admission = runtime
            .handle
            .inbox_admit(InboxDraft::queue(item_id, text))
            .map_err(crate::service::map_sdk_error)?;
        let enqueued = admission.enqueued_event.as_ref().map(SdkEvent::from);
        Ok(json!({
            "item": serde_json::to_value(&admission.item).unwrap_or(Value::Null),
            "duplicate": admission.duplicate,
            "wake": admission.wake,
            "enqueued_event": enqueued,
        }))
    }

    /// Issue a single-use WebSocket ticket for an authenticated context.
    pub fn issue_ticket(&self, context: AuthContext) -> Result<(String, u64), ApiError> {
        let token = crate::auth::generate_token()
            .map_err(|error| ApiError::new(ApiErrorCode::Internal, error))?;
        let ticket = format!("wt-{}", &token[..32]);
        let now = now_ms().max(0) as u64;
        let mut tickets = self.tickets.lock().unwrap_or_else(|e| e.into_inner());
        tickets.retain(|_, stored| stored.expires_at_ms > now);
        tickets.insert(
            ticket.clone(),
            WsTicket {
                context,
                expires_at_ms: now + WS_TICKET_TTL_MS,
            },
        );
        Ok((ticket, WS_TICKET_TTL_MS))
    }

    /// Consume a single-use WebSocket ticket (expired/unknown → None).
    pub fn consume_ticket(&self, ticket: &str) -> Option<AuthContext> {
        let now = now_ms().max(0) as u64;
        let stored = self
            .tickets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(ticket)?;
        (stored.expires_at_ms > now).then_some(stored.context)
    }
}

fn new_item_id() -> Result<String, ApiError> {
    let token = crate::auth::generate_token()
        .map_err(|error| ApiError::new(ApiErrorCode::Internal, error))?;
    Ok(format!("q-{}", &token[..16]))
}

fn validate_item_id(item_id: &str) -> Result<(), ApiError> {
    let valid = !item_id.is_empty()
        && item_id.len() <= MAX_ITEM_ID_CHARS
        && item_id != "."
        && item_id != ".."
        && item_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'));
    if valid {
        Ok(())
    } else {
        Err(ApiError::new(
            ApiErrorCode::InvalidRequest,
            "item_id must match [A-Za-z0-9._-]{1,128} and not be '.' or '..'",
        ))
    }
}
