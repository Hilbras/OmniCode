//! Pure replay: fold a wire log into a [`SessionState`].

use omnicode_protocol::{EventKind, EventRecord};
use serde::{Deserialize, Serialize};

use crate::{KernelError, Result};

/// Minimal projected state for M0 — grows with the protocol.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionState {
    pub session_id: String,
    pub title: Option<String>,
    pub turn: u64,
    pub pending_approvals: Vec<String>,
    pub events: u64,
    pub last_hash: String,
}

/// Replay engine over a list of records.
#[derive(Debug, Clone)]
pub struct Replay {
    records: Vec<EventRecord>,
}

impl Replay {
    pub fn new(records: Vec<EventRecord>) -> Self {
        Self { records }
    }

    pub fn records(&self) -> &[EventRecord] {
        &self.records
    }

    /// Fold to `upto_seq` (inclusive; `None` = all records).
    pub fn fold(&self, upto_seq: Option<u64>) -> Result<SessionState> {
        let mut state = SessionState::default();
        for record in &self.records {
            if upto_seq.is_some_and(|max| record.seq > max) {
                break;
            }
            self.apply(&mut state, record)?;
        }
        Ok(state)
    }

    fn apply(&self, state: &mut SessionState, record: &EventRecord) -> Result<()> {
        if state.session_id.is_empty() {
            state.session_id = record.session_id.clone();
        }
        state.events += 1;
        state.last_hash = record.hash.clone();
        let kind = EventKind::parse(&record.kind);
        match kind {
            Some(EventKind::SessionCreated) => {
                if let Some(title) = record.payload.get("title").and_then(|v| v.as_str()) {
                    state.title = Some(title.to_string());
                }
            }
            Some(EventKind::SessionRenamed) => {
                if let Some(title) = record.payload.get("title").and_then(|v| v.as_str()) {
                    state.title = Some(title.to_string());
                }
            }
            Some(EventKind::PromptSubmitted) => {
                state.turn += 1;
            }
            Some(EventKind::ApprovalRequested) => {
                if let Some(id) = record.payload.get("approval_id").and_then(|v| v.as_str()) {
                    state.pending_approvals.push(id.to_string());
                }
            }
            Some(EventKind::ApprovalDecided) => {
                if let Some(id) = record.payload.get("approval_id").and_then(|v| v.as_str()) {
                    state.pending_approvals.retain(|p| p != id);
                }
            }
            Some(EventKind::SessionUndone) => {
                state.turn = state.turn.saturating_sub(1);
            }
            Some(_) | None => {}
        }
        if record.v > omnicode_protocol::WIRE_VERSION {
            return Err(KernelError::Protocol(
                omnicode_protocol::ProtoError::UnsupportedWireVersion(record.v),
            ));
        }
        Ok(())
    }
}
