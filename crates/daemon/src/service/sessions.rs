//! Session service layer: one shared `SessionHandle` per session id, lazy
//! runtimes, archive markers and session CRUD helpers.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use omnicode_protocol::SessionMeta;
use omnicode_sdk::approvals::{ApprovalRequest, QuestionAnswer, QuestionRequest};
use omnicode_sdk::events::SdkEvent;
use omnicode_sdk::harness::{Harness, HarnessOptions};
use omnicode_sdk::{LogListener, SdkError, SessionHandle};
use serde_json::{Value, json};

use crate::auth::AuthContext;
use crate::error::{ApiError, ApiErrorCode, DaemonError};
use crate::feed::{EventFeed, FEED_QUEUE_CAPACITY};
use crate::service::broker::{Broker, DEFAULT_APPROVAL_TIMEOUT_MS};
use crate::state::now_ms;

/// Per-session runtime cached by the service (single handle per session).
pub struct SessionRuntime {
    pub id: String,
    pub handle: SessionHandle,
    pub(crate) lease: Mutex<Option<crate::service::WriterLease>>,
    pub(crate) active_prompt: AtomicBool,
    /// Keeps this session's events flowing into the shared encode-once feed.
    pub(crate) _listener: Option<LogListener>,
}

impl SessionRuntime {
    pub fn is_prompt_running(&self) -> bool {
        self.active_prompt.load(std::sync::atomic::Ordering::SeqCst)
    }
}

pub(crate) struct WsTicket {
    pub(crate) context: AuthContext,
    pub(crate) expires_at_ms: u64,
}

/// Daemon session service wrapping the SDK harness.
pub struct SessionService {
    pub(crate) harness: Harness,
    pub(crate) broker: Broker,
    pub(crate) runtimes: Mutex<HashMap<String, Arc<SessionRuntime>>>,
    pub(crate) tickets: Mutex<HashMap<String, WsTicket>>,
    /// Server-scoped event feed every session runtime publishes into.
    pub(crate) feed: EventFeed,
}

impl std::fmt::Debug for SessionService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionService")
            .field(
                "runtimes",
                &self.runtimes.lock().map(|r| r.len()).unwrap_or(0),
            )
            .finish()
    }
}

impl SessionService {
    pub fn new(home: &Path) -> Result<Self, DaemonError> {
        Self::with_feed_capacity(home, None)
    }

    /// Service with an explicit per-connection event queue capacity.
    pub fn with_feed_capacity(
        home: &Path,
        feed_capacity: Option<usize>,
    ) -> Result<Self, DaemonError> {
        let options = HarnessOptions::new(home).with_cwd(home);
        let harness = Harness::with_options(options).map_err(|error| {
            DaemonError::Config(format!("open session store: {}", error.message))
        })?;
        Ok(Self {
            harness,
            broker: Broker::new(DEFAULT_APPROVAL_TIMEOUT_MS),
            runtimes: Mutex::new(HashMap::new()),
            tickets: Mutex::new(HashMap::new()),
            feed: EventFeed::with_capacity(feed_capacity.unwrap_or(FEED_QUEUE_CAPACITY)),
        })
    }

    pub fn broker(&self) -> &Broker {
        &self.broker
    }

    pub fn harness(&self) -> &Harness {
        &self.harness
    }

    pub fn feed(&self) -> &EventFeed {
        &self.feed
    }

    fn make_runtime(&self, handle: SessionHandle) -> Arc<SessionRuntime> {
        let id = handle.id();
        let feed = self.feed.clone();
        let feed_sid = id.clone();
        // Synchronous, bufferless: one encode per event, shared by subscribers.
        let listener = handle
            .add_log_listener(Arc::new(move |event| feed.publish(&feed_sid, &event)))
            .ok();
        let approval_broker = self.broker.clone();
        let approval_sid = id.clone();
        handle.set_approval_handler(Arc::new(move |request: ApprovalRequest| {
            approval_broker.approval(&approval_sid, request)
        }));
        let question_broker = self.broker.clone();
        let question_handle = handle.clone();
        let question_sid = id.clone();
        handle.set_question_handler(Arc::new(move |request: QuestionRequest| {
            ask_question_recorded(&question_broker, &question_handle, &question_sid, request)
        }));
        Arc::new(SessionRuntime {
            id,
            handle,
            lease: Mutex::new(None),
            active_prompt: AtomicBool::new(false),
            _listener: listener,
        })
    }

    /// Get (or lazily open) the shared runtime for a session id.
    pub fn runtime(&self, id: &str) -> Result<Arc<SessionRuntime>, ApiError> {
        if let Some(runtime) = self
            .runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
        {
            return Ok(runtime);
        }
        let handle = self.harness.get_session(id).map_err(map_sdk_error)?;
        let runtime = self.make_runtime(handle);
        let mut runtimes = self.runtimes.lock().unwrap_or_else(|e| e.into_inner());
        Ok(runtimes
            .entry(runtime.id.clone())
            .or_insert(runtime)
            .clone())
    }

    pub fn create_session(
        &self,
        title: &str,
        work_dir: &str,
    ) -> Result<Arc<SessionRuntime>, ApiError> {
        let handle = self
            .harness
            .create_session_in(title, work_dir)
            .map_err(map_sdk_error)?;
        let runtime = self.make_runtime(handle);
        self.runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(runtime.id.clone(), runtime.clone());
        Ok(runtime)
    }

    pub fn cache_handle(&self, handle: SessionHandle) -> Arc<SessionRuntime> {
        let runtime = self.make_runtime(handle);
        self.runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(runtime.id.clone(), runtime.clone());
        runtime
    }

    pub(crate) fn drop_runtime(&self, id: &str) {
        self.runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        self.feed.remove_session(id);
        self.broker.cancel_session(id);
    }

    pub fn delete_session(&self, id: &str) -> Result<(), ApiError> {
        let runtime = self.runtime(id)?;
        if runtime.is_prompt_running() {
            return Err(ApiError::new(
                ApiErrorCode::SessionBusy,
                "cannot delete a session while a prompt is running",
            ));
        }
        self.harness.delete_session(id).map_err(map_sdk_error)?;
        self.drop_runtime(id);
        Ok(())
    }

    pub fn list_sessions(&self, include_archived: bool) -> Result<Vec<Value>, ApiError> {
        let metas = self.harness.list_sessions().map_err(map_sdk_error)?;
        let mut out = Vec::new();
        for meta in metas {
            let archived = self.harness.session_is_archived(&meta.id).unwrap_or(false);
            if archived && !include_archived {
                continue;
            }
            out.push(meta_json(&meta, archived));
        }
        Ok(out)
    }

    pub fn session_view(&self, runtime: &SessionRuntime) -> Result<Value, ApiError> {
        let meta = runtime.handle.meta();
        let archived = runtime.handle.is_archived();
        let mut value = meta_json(&meta, archived);
        value["last_seq"] = json!(runtime.handle.last_seq().map_err(map_sdk_error)?);
        value["permission_mode"] = json!(runtime.handle.permission_mode());
        value["plan_mode"] = json!(runtime.handle.plan_mode());
        value["prompt_running"] = json!(runtime.is_prompt_running());
        value["profile"] = match runtime.handle.main_agent_profile() {
            Some(profile) => json!({
                "name": profile.name,
                "file": profile.file.map(|path| path.display().to_string()),
            }),
            None => Value::Null,
        };
        let lease = runtime
            .lease
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .filter(|lease| lease.expires_at_ms > now_ms().max(0) as u64);
        value["lease"] = json!(lease);
        Ok(value)
    }

    pub fn set_archived(
        &self,
        runtime: &SessionRuntime,
        archived: bool,
    ) -> Result<(Value, SdkEvent), ApiError> {
        let event = runtime
            .handle
            .set_archived(archived)
            .map_err(map_sdk_error)?;
        let view = self.session_view(runtime)?;
        Ok((view, event))
    }
}

fn meta_json(meta: &SessionMeta, archived: bool) -> Value {
    let mut value = serde_json::to_value(meta).unwrap_or_else(|_| json!({}));
    value["archived"] = json!(archived);
    value
}

/// Run a brokered question and record answered/dismissed results as a durable
/// `note { question_answered }` event on the session wire log.
pub fn ask_question_recorded(
    broker: &Broker,
    handle: &SessionHandle,
    session_id: &str,
    request: QuestionRequest,
) -> QuestionAnswer {
    let tool_call_id = request.tool_call_id.clone();
    let answer = broker.question(session_id, request);
    let note = match &answer {
        QuestionAnswer::Answered(answers) => Some(json!({
            "question_answered": {
                "tool_call_id": tool_call_id,
                "answers": answers,
                "dismissed": false,
            }
        })),
        QuestionAnswer::Dismissed => Some(json!({
            "question_answered": {
                "tool_call_id": tool_call_id,
                "answers": {},
                "dismissed": true,
            }
        })),
        QuestionAnswer::Unsupported => None,
    };
    if let Some(note) = note {
        let _ = handle.append_event("note", note);
    }
    answer
}

/// Map SDK error codes onto the daemon API error table.
pub fn map_sdk_error(error: SdkError) -> ApiError {
    let code = match error.code.as_str() {
        "session_not_found" => ApiErrorCode::NotFound,
        "session_exists" | "import_conflict" | "message_conflict" | "inbox_conflict"
        | "prompt_not_found" | "invalid_state" => ApiErrorCode::Conflict,
        "config_error" => ApiErrorCode::InvalidRequest,
        _ => ApiErrorCode::Internal,
    };
    ApiError::new(code, error.message)
}
