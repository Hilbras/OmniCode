//! Process-local execution coordinator + write-ahead claim guard (spec 0050b).
//!
//! The coordinator is keyed only by session id. `begin` joins an active
//! execution for the same session (waiting for it to finish), while different
//! sessions proceed concurrently. `wake` is the doorbell: repeated rings while
//! a wake is pending coalesce into one follow-up flag consumed by the next
//! `begin` (`lease.follow_up()`). `interrupt` cancels the active token without
//! touching pending input. `active()` is only a process-local snapshot.

use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex, OnceLock};

use omnicode_agent::CancelToken;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Result of ringing the execution doorbell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WakeOutcome {
    /// No wake was pending: a new busy period should start.
    Woke,
    /// A wake was already pending or the session is active: coalesced.
    Coalesced,
}

#[derive(Default)]
struct SessionSlot {
    active: bool,
    pending_wake: bool,
    token: Option<CancelToken>,
    wakes: u64,
}

#[derive(Default)]
struct State {
    slots: BTreeMap<String, SessionSlot>,
}

/// Process-local execution coordinator.
#[derive(Default)]
pub struct ExecutionCoordinator {
    state: Mutex<State>,
    cv: Condvar,
}

impl ExecutionCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Join any active execution for `session_id`, then start a busy period.
    /// The returned lease exposes the cancel token and whether the wake that
    /// started this period was a coalesced follow-up.
    pub fn begin(&self, session_id: &str) -> ExecutionLease<'_> {
        let mut state = self.lock();
        loop {
            let active = state.slots.get(session_id).is_some_and(|s| s.active);
            if !active {
                break;
            }
            state = self.cv.wait(state).unwrap_or_else(|e| e.into_inner());
        }
        let slot = state.slots.entry(session_id.to_string()).or_default();
        slot.active = true;
        let token = CancelToken::new();
        slot.token = Some(token.clone());
        let follow_up = std::mem::take(&mut slot.pending_wake);
        ExecutionLease {
            coord: self,
            session_id: session_id.to_string(),
            token,
            follow_up,
            released: false,
        }
    }

    /// Ring the doorbell for `session_id`. Wakes coalesce into one pending
    /// follow-up drain; while a session is active the wake schedules that
    /// follow-up without starting concurrent execution.
    pub fn wake(&self, session_id: &str) -> WakeOutcome {
        let mut state = self.lock();
        let slot = state.slots.entry(session_id.to_string()).or_default();
        slot.wakes += 1;
        if slot.pending_wake {
            return WakeOutcome::Coalesced;
        }
        slot.pending_wake = true;
        if slot.active {
            WakeOutcome::Coalesced
        } else {
            WakeOutcome::Woke
        }
    }

    /// Interrupt the active local execution for `session_id` without deleting
    /// pending input. Returns false when nothing is active.
    pub fn interrupt(&self, session_id: &str) -> bool {
        let mut state = self.lock();
        let Some(slot) = state.slots.get_mut(session_id) else {
            return false;
        };
        if !slot.active {
            return false;
        }
        if let Some(token) = &slot.token {
            token.cancel();
        }
        true
    }

    /// Process-local snapshot of active session ids (sorted).
    pub fn active(&self) -> Vec<String> {
        let state = self.lock();
        state
            .slots
            .iter()
            .filter(|(_, slot)| slot.active)
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub fn is_active(&self, session_id: &str) -> bool {
        self.lock()
            .slots
            .get(session_id)
            .is_some_and(|slot| slot.active)
    }

    /// Whether a coalesced wake is waiting for the next busy period.
    pub fn has_pending_wake(&self, session_id: &str) -> bool {
        self.lock()
            .slots
            .get(session_id)
            .is_some_and(|slot| slot.pending_wake)
    }

    /// Total doorbell rings observed for `session_id` (after coalescing).
    pub fn wake_count(&self, session_id: &str) -> u64 {
        self.lock()
            .slots
            .get(session_id)
            .map(|slot| slot.wakes)
            .unwrap_or(0)
    }
}

/// Process-global coordinator used by `SessionHandle`.
pub fn global() -> &'static ExecutionCoordinator {
    static GLOBAL: OnceLock<ExecutionCoordinator> = OnceLock::new();
    GLOBAL.get_or_init(ExecutionCoordinator::new)
}

/// Active busy-period lease; dropping it releases the session for the next
/// execution (the next waiter/enqueue proceeds).
pub struct ExecutionLease<'a> {
    coord: &'a ExecutionCoordinator,
    session_id: String,
    token: CancelToken,
    follow_up: bool,
    released: bool,
}

impl ExecutionLease<'_> {
    pub fn token(&self) -> CancelToken {
        self.token.clone()
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// True when this busy period was started by a coalesced wake.
    pub fn follow_up(&self) -> bool {
        self.follow_up
    }
}

impl Drop for ExecutionLease<'_> {
    fn drop(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        let mut state = self.coord.lock();
        if let Some(slot) = state.slots.get_mut(&self.session_id) {
            slot.active = false;
            slot.token = None;
        }
        self.coord.cv.notify_all();
    }
}

/// Write-ahead claim guard for one busy period. Appends `execution_released`
/// on explicit release or on drop (failure); a process crash/forget leaves
/// the claim durable for startup recovery.
pub struct ClaimGuard {
    handle: SessionHandle,
    claim_id: String,
    active: bool,
}

impl ClaimGuard {
    /// Commit a new claim at busy-period start and return its guard.
    pub fn begin(handle: &SessionHandle) -> SdkResult<Self> {
        let claim_id = omnicode_session::new_claim_id();
        handle.append_event("execution_claimed", json!({ "claim_id": claim_id }))?;
        Ok(Self {
            handle: handle.clone(),
            claim_id,
            active: true,
        })
    }

    /// Adopt a claim that was already committed (for example by recovery).
    pub fn adopt(handle: &SessionHandle, claim_id: impl Into<String>) -> Self {
        Self {
            handle: handle.clone(),
            claim_id: claim_id.into(),
            active: true,
        }
    }

    pub fn claim_id(&self) -> &str {
        &self.claim_id
    }

    /// Leave the claim active without releasing it (models an unclean death
    /// for crash-simulation tests; startup recovery reclaims it).
    pub fn abandon(mut self) {
        self.active = false;
    }

    /// Release the claim with a terminal outcome.
    pub fn release(mut self, outcome: &str) -> SdkResult<Option<SdkEvent>> {
        self.active = false;
        self.release_now(outcome)
    }

    fn release_now(&self, outcome: &str) -> SdkResult<Option<SdkEvent>> {
        let id = self.handle.id();
        let record = self.handle.with_store(|store| {
            store
                .release_execution(&id, &self.claim_id, outcome)
                .map_err(SdkError::from)
        })?;
        match record {
            Some(record) => {
                self.handle.emit_record(&record);
                Ok(Some(SdkEvent::from(&record)))
            }
            None => Ok(None),
        }
    }
}

impl Drop for ClaimGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = self.release_now(omnicode_session::claims::OUTCOME_FAILURE);
        }
    }
}

impl SessionHandle {
    /// Ring the doorbell for this session.
    pub fn wake(&self) -> WakeOutcome {
        global().wake(&self.id())
    }

    /// Whether this session currently has a local active execution.
    pub fn is_executing(&self) -> bool {
        global().is_active(&self.id())
    }

    /// Interrupt local execution without deleting pending inbox input.
    pub fn interrupt(&self) -> bool {
        global().interrupt(&self.id())
    }

    /// Active write-ahead execution claim for this session, if any.
    pub fn active_claim(&self) -> SdkResult<Option<omnicode_session::ExecutionClaim>> {
        let id = self.id();
        self.with_store(|store| store.active_claim(&id).map_err(SdkError::from))
    }
}
