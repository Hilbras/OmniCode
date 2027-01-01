//! SessionHandle: prompt/steer/cancel, approvals, event cursor streams.
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::approvals::{ApprovalHandler, QuestionHandler};
use crate::errors::{SdkError, SdkResult};
use crate::events::{EventFilter, EventStream, SdkEvent};
use crate::harness::HarnessOptions;
use omnicode_protocol::SessionMeta;
pub use omnicode_session::inbox::{
    DeliveryBoundary, InboxAdmission, InboxDelivery, InboxDraft, InboxItem, InboxStatus,
};
use omnicode_session::{MAIN_AGENT, SessionStore};

/// Subscriber callback for live events.
type EventCallback = Arc<dyn Fn(SdkEvent) + Send + Sync>;
/// Follow-log subscriber entry (id + callback).
type LogSubscribers = Arc<Mutex<Vec<(u64, EventCallback)>>>;

/// Result of one prompt turn (events recorded for the turn).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Turn {
    pub session_id: String,
    pub turn: u64,
    pub seq: u64,
    pub events: Vec<SdkEvent>,
}

/// A live session handle bound to a harness. Cheap to clone; clones share the
/// same subscribers, settings and active turn cancellation token.
#[derive(Clone)]
pub struct SessionHandle {
    pub(crate) store: Arc<Mutex<SessionStore>>,
    pub(crate) meta: Arc<Mutex<SessionMeta>>,
    pub(crate) options: HarnessOptions,
    subscribers: Arc<Mutex<Vec<EventCallback>>>,
    pub(crate) log_subscribers: LogSubscribers,
    pub(crate) next_log_id: Arc<std::sync::atomic::AtomicU64>,
    approval_handler: Arc<Mutex<Option<ApprovalHandler>>>,
    question_handler: Arc<Mutex<Option<QuestionHandler>>>,
    model_override: Arc<Mutex<Option<String>>>,
    active_cancel: Arc<Mutex<Option<omnicode_agent::CancelToken>>>,
    pub(crate) active_steer: Arc<Mutex<Option<omnicode_agent::SteerInbox>>>,
    plan_mode: Arc<Mutex<Option<bool>>>,
    pub(crate) permission_mode: Arc<Mutex<Option<String>>>,
    /// Transient per-handle permission override (print mode `auto` for one
    /// run); never written to the wire log.
    pub(crate) permission_transient: Arc<Mutex<Option<String>>>,
    /// Hidden next prompt (goal continuation): skip the visible prompt line.
    pub(crate) hidden_next_prompt: Arc<Mutex<bool>>,
    pub(crate) hint_cache: Arc<omnicode_tools::hints::HintCache>,
    /// Session-scoped read-before-write/stale-file cache shared with tools.
    pub(crate) file_cache: Arc<omnicode_tools::FileReadCache>,
    pub(crate) lsp_port: Arc<dyn omnicode_tools::LspPort>,
}

impl SessionHandle {
    pub(crate) fn new(
        store: Arc<Mutex<SessionStore>>,
        meta: SessionMeta,
        options: HarnessOptions,
    ) -> Self {
        let hint_cache = Arc::new(omnicode_tools::hints::HintCache::new(&options.cwd));
        let file_cache = Arc::new(omnicode_tools::FileReadCache::new());
        Self {
            store,
            meta: Arc::new(Mutex::new(meta)),
            lsp_port: crate::lsp_runtime::port_for(&options),
            options,
            subscribers: Arc::new(Mutex::new(Vec::new())),
            log_subscribers: Arc::new(Mutex::new(Vec::new())),
            next_log_id: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            approval_handler: Arc::new(Mutex::new(None)),
            question_handler: Arc::new(Mutex::new(None)),
            model_override: Arc::new(Mutex::new(None)),
            active_cancel: Arc::new(Mutex::new(None)),
            active_steer: Arc::new(Mutex::new(None)),
            plan_mode: Arc::new(Mutex::new(None)),
            permission_mode: Arc::new(Mutex::new(None)),
            permission_transient: Arc::new(Mutex::new(None)),
            hidden_next_prompt: Arc::new(Mutex::new(false)),
            hint_cache,
            file_cache,
        }
    }

    pub(crate) fn with_store<T>(
        &self,
        f: impl FnOnce(&SessionStore) -> SdkResult<T>,
    ) -> SdkResult<T> {
        let guard = self
            .store
            .lock()
            .map_err(|e| SdkError::internal(e.to_string()))?;
        f(&guard)
    }

    pub fn id(&self) -> String {
        self.meta.lock().map(|m| m.id.clone()).unwrap_or_default()
    }

    pub fn meta(&self) -> SessionMeta {
        self.meta
            .lock()
            .map(|m| m.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    pub fn home(&self) -> &std::path::Path {
        self.options.home.as_path()
    }

    /// Whether the workspace is trusted (gates project skill discovery).
    pub fn trusted(&self) -> bool {
        self.options.trusted
    }

    /// Subscribe to live events; returns a handle guard is unnecessary (session-scoped).
    pub fn on_event(&self, cb: impl Fn(SdkEvent) + Send + Sync + 'static) {
        if let Ok(mut subs) = self.subscribers.lock() {
            subs.push(Arc::new(cb));
        }
    }

    fn emit(&self, event: SdkEvent) {
        let subs = self
            .subscribers
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        for cb in subs {
            cb(event.clone());
        }
        let log_subs = self
            .log_subscribers
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        for (_, cb) in log_subs {
            cb(event.clone());
        }
    }
    pub(crate) fn emit_record(&self, record: &omnicode_protocol::EventRecord) {
        self.emit(SdkEvent::from(record));
    }
    pub fn emit_ephemeral(&self, kind: &str, payload: Value) {
        self.emit(SdkEvent {
            seq: 0,
            kind: kind.to_string(),
            ts: omnicode_kernel::now_ms(),
            session_id: self.id(),
            agent_id: "main".to_string(),
            payload,
            hash: String::new(),
        });
    }

    /// Register the cancel token for the currently running prompt turn.
    pub fn set_active_cancel(&self, token: Option<omnicode_agent::CancelToken>) {
        if let Ok(mut slot) = self.active_cancel.lock() {
            *slot = token;
        }
    }

    /// Clear the active cancel token only when it is still `token` (an older
    /// turn's worker must not clear a newer turn's token).
    pub fn clear_active_cancel(&self, token: &omnicode_agent::CancelToken) {
        if let Ok(mut slot) = self.active_cancel.lock()
            && slot.as_ref().is_some_and(|t| t.same(token))
        {
            *slot = None;
        }
    }

    /// Register the steer inbox for the currently running prompt turn.
    pub fn set_active_steer(&self, inbox: Option<omnicode_agent::SteerInbox>) {
        if let Ok(mut slot) = self.active_steer.lock() {
            *slot = inbox;
        }
    }

    /// Clear the active steer inbox only when it is still `inbox`.
    pub fn clear_active_steer(&self, inbox: &omnicode_agent::SteerInbox) {
        if let Ok(mut slot) = self.active_steer.lock()
            && slot.as_ref().is_some_and(|s| s.same(inbox))
        {
            *slot = None;
        }
    }

    /// Whether a prompt turn is currently running on this handle.
    pub fn has_active_turn(&self) -> bool {
        self.active_cancel
            .lock()
            .map(|slot| slot.is_some())
            .unwrap_or(false)
    }

    /// Set the approval handler (defaults to deny-all in headless use).
    pub fn set_approval_handler(&self, handler: ApprovalHandler) {
        if let Ok(mut slot) = self.approval_handler.lock() {
            *slot = Some(handler);
        }
    }

    /// Set the question handler.
    pub fn set_question_handler(&self, handler: QuestionHandler) {
        if let Ok(mut slot) = self.question_handler.lock() {
            *slot = Some(handler);
        }
    }

    /// Read all events (projection of the wire log).
    pub fn events(&self) -> SdkResult<Vec<SdkEvent>> {
        let id = self.id();
        let records = self.with_store(|s| s.records(&id, MAIN_AGENT).map_err(SdkError::from))?;
        Ok(EventStream::new(&records).after(0, &EventFilter::all()))
    }

    /// Cursor replay: events with `seq > after`.
    pub fn events_after(&self, after: u64, filter: &EventFilter) -> SdkResult<Vec<SdkEvent>> {
        let id = self.id();
        let records = self.with_store(|s| s.records(&id, MAIN_AGENT).map_err(SdkError::from))?;
        Ok(EventStream::new(&records).after(after, filter))
    }

    /// Current cursor (last seq).
    pub fn last_seq(&self) -> SdkResult<u64> {
        let id = self.id();
        let records = self.with_store(|s| s.records(&id, MAIN_AGENT).map_err(SdkError::from))?;
        Ok(EventStream::new(&records).last_seq())
    }

    /// Append an arbitrary event (used by the host loop and tests) and notify subscribers.
    pub fn append_event(&self, kind: &str, payload: Value) -> SdkResult<SdkEvent> {
        let id = self.id();
        let record = self.with_store(|s| {
            s.append_event(&id, MAIN_AGENT, kind, payload)
                .map_err(SdkError::from)
        })?;
        let event = SdkEvent::from(&record);
        self.emit(event.clone());
        Ok(event)
    }

    /// Submit a prompt.
    ///
    /// When a provider/model is configured (`config.toml` or credentials), this
    /// runs the full agent loop (model → tool calls → settle) and records every
    /// event. Otherwise it keeps the record-only behavior used by pure event-log
    /// tests.
    pub fn prompt(&self, text: &str) -> SdkResult<Turn> {
        let id = self.id();
        let lease = crate::execution::global().begin(&id);
        let mut config = omnicode_config::layered::read_layered(&self.options.home)
            .map_err(|e| SdkError::config(e.to_string()))?
            .unwrap_or_default();
        self.apply_permission_override(&mut config);
        if crate::runtime::runtime_configured(&config, &self.options.home) {
            let approval: crate::approvals::ApprovalHandler = self
                .approval_handler
                .lock()
                .ok()
                .and_then(|slot| slot.clone())
                .unwrap_or_else(|| std::sync::Arc::new(crate::approvals::deny_all));
            let plan_mode = self
                .plan_mode
                .lock()
                .ok()
                .and_then(|slot| *slot)
                .unwrap_or(self.options.plan_mode);
            let question = self
                .question_handler
                .lock()
                .ok()
                .and_then(|slot| slot.clone());
            let interactions = crate::runtime::PromptInteractions { approval, question };
            return crate::runtime::run_prompt(
                self,
                &config,
                &self.options.cwd,
                text,
                self.model_override().as_deref(),
                interactions,
                plan_mode,
                lease.token(),
            );
        }
        crate::cron_runtime::tick_all(self, &config, &self.options.cwd);
        let event = self.append_event("prompt_submitted", json!({ "text": text }))?;
        let id = self.id();
        let state = self.with_store(|s| s.replay(&id, MAIN_AGENT, None).map_err(SdkError::from))?;
        Ok(Turn {
            session_id: self.id(),
            turn: state.turn,
            seq: event.seq,
            events: vec![event],
        })
    }

    /// Optional per-session model alias override (`provider/model`).
    pub(crate) fn model_override(&self) -> Option<String> {
        self.model_override
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
    }

    /// Set a per-session model alias override (`provider/model`).
    pub fn set_model_override(&self, alias: Option<String>) {
        if let Ok(mut slot) = self.model_override.lock() {
            *slot = alias;
        }
    }

    /// Cancel the active turn: signals the running agent loop (if any) and
    /// records the request on the wire log.
    pub fn cancel(&self) -> SdkResult<SdkEvent> {
        crate::execution::global().interrupt(&self.id());
        if let Ok(slot) = self.active_cancel.lock()
            && let Some(token) = slot.as_ref()
        {
            token.cancel();
        }
        self.append_event("note", json!({ "cancel_requested": true }))
    }

    /// Toggle plan mode for subsequent turns (old `setPlanMode`).
    pub fn set_plan_mode(&self, enabled: bool) -> SdkResult<SdkEvent> {
        if enabled {
            crate::plan::ensure_plan_dir(&self.options.home, &self.id())
                .map_err(|e| SdkError::internal(e.to_string()))?;
        }
        if let Ok(mut slot) = self.plan_mode.lock() {
            *slot = Some(enabled);
        }
        self.append_event("note", json!({ "plan_mode": enabled }))
    }

    /// Path of the current plan file for this session.
    pub fn plan_file_path(&self) -> std::path::PathBuf {
        crate::plan::plan_file_path(&self.options.home, &self.id())
    }

    /// Clear the current plan file (`/plan clear`).
    pub fn clear_plan(&self) -> SdkResult<()> {
        crate::plan::clear_plan_file(&self.options.home, &self.id())
            .map(|_| ())
            .map_err(|e| SdkError::internal(e.to_string()))
    }

    /// Update the cached plan-mode flag without appending a note event (the
    /// runtime already recorded the exit in the wire log).
    pub fn set_plan_mode_silent(&self, enabled: bool) {
        if let Ok(mut slot) = self.plan_mode.lock() {
            *slot = Some(enabled);
        }
    }

    /// Whether plan mode is currently on for this handle.
    pub fn plan_mode(&self) -> bool {
        self.plan_mode
            .lock()
            .ok()
            .and_then(|slot| *slot)
            .unwrap_or(self.options.plan_mode)
    }

    /// Record the selected model/thinking effort.
    pub fn set_model(&self, provider: &str, model: &str, effort: &str) -> SdkResult<SdkEvent> {
        self.append_event(
            "note",
            json!({ "provider": provider, "model": model, "effort": effort }),
        )
    }

    /// Rename the session.
    pub fn rename(&self, title: &str) -> SdkResult<SessionMeta> {
        let id = self.id();
        let meta = self.with_store(|s| s.rename(&id, title).map_err(SdkError::from))?;
        if let Ok(mut slot) = self.meta.lock() {
            *slot = meta.clone();
        }
        Ok(meta)
    }

    /// Undo the last turn.
    pub fn undo(&self) -> SdkResult<u64> {
        let id = self.id();
        self.with_store(|s| s.undo(&id).map_err(SdkError::from))
    }

    /// Export this session.
    pub fn export(&self) -> SdkResult<Value> {
        let id = self.id();
        self.with_store(|s| s.export(&id).map_err(SdkError::from))
    }
}
