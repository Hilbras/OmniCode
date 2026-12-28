//! Session durable log surface (spec 0050b): exclusive-cursor replay over the
//! main session wire sequence, excluding live-only delta kinds.

use omnicode_kernel::Result;
use omnicode_protocol::EventRecord;

use crate::{MAIN_AGENT, SessionStore};

/// Live-only event kinds that must never appear in replayed history.
pub const LIVE_ONLY_KINDS: &[&str] = &[
    "assistant_delta",
    "tool_output",
    "tool_call_delta",
    "turn_step",
    "child_event",
];

/// Whether `kind` is a live-only delta excluded from durable replay.
pub fn is_live_only(kind: &str) -> bool {
    LIVE_ONLY_KINDS.contains(&kind)
}

impl SessionStore {
    /// Durable session log events after the exclusive sequence `after`,
    /// ascending, filtered to exclude live-only delta kinds. Verifies the
    /// session exists (`SessionNotFound` otherwise); there is no finite
    /// history endpoint beyond this cursor replay.
    pub fn events_after(&self, session_id: &str, after: u64) -> Result<Vec<EventRecord>> {
        self.open_session(session_id)?;
        let records = self.records(session_id, MAIN_AGENT)?;
        Ok(records
            .into_iter()
            .filter(|record| record.seq > after && !is_live_only(&record.kind))
            .collect())
    }

    /// Last durable session sequence (0 for an empty session).
    pub fn log_watermark(&self, session_id: &str) -> Result<u64> {
        self.open_session(session_id)?;
        let records = self.records(session_id, MAIN_AGENT)?;
        Ok(records.last().map(|record| record.seq).unwrap_or(0))
    }
}
