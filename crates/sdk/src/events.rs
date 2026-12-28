//! Event projection + cursor replay: `events_after(seq)` resumes a stream.

use omnicode_protocol::EventRecord;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One SDK event: kind + monotonic cursor (`seq`) + payload, derived from a wire record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SdkEvent {
    /// Per-agent cursor (wire `seq`).
    pub seq: u64,
    pub kind: String,
    pub ts: i64,
    pub session_id: String,
    pub agent_id: String,
    pub payload: Value,
    #[serde(default)]
    pub hash: String,
}

impl From<&EventRecord> for SdkEvent {
    fn from(r: &EventRecord) -> Self {
        Self {
            seq: r.seq,
            kind: r.kind.clone(),
            ts: r.ts,
            session_id: r.session_id.clone(),
            agent_id: r.agent_id.clone(),
            payload: r.payload.clone(),
            hash: r.hash.clone(),
        }
    }
}

/// Optional filter for event subscriptions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EventFilter {
    /// Only these kinds (empty = all).
    #[serde(default)]
    pub kinds: Vec<String>,
}

impl EventFilter {
    pub fn all() -> Self {
        Self::default()
    }

    pub fn kinds(kinds: &[&str]) -> Self {
        Self {
            kinds: kinds.iter().map(|s| s.to_string()).collect(),
        }
    }

    pub fn matches(&self, kind: &str) -> bool {
        self.kinds.is_empty() || self.kinds.iter().any(|k| k == kind)
    }
}

/// Replayable event stream over a slice of records.
#[derive(Debug, Clone, Default)]
pub struct EventStream {
    events: Vec<SdkEvent>,
}

impl EventStream {
    pub fn new(records: &[EventRecord]) -> Self {
        Self {
            events: records.iter().map(SdkEvent::from).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// All events with `seq > after`, filtered.
    pub fn after(&self, after: u64, filter: &EventFilter) -> Vec<SdkEvent> {
        self.events
            .iter()
            .filter(|e| e.seq > after && filter.matches(&e.kind))
            .cloned()
            .collect()
    }

    /// Events in a closed range `[from, to]`.
    pub fn range(&self, from: u64, to: u64) -> Vec<SdkEvent> {
        self.events
            .iter()
            .filter(|e| e.seq >= from && e.seq <= to)
            .cloned()
            .collect()
    }

    /// Last cursor (0 when empty).
    pub fn last_seq(&self) -> u64 {
        self.events.last().map(|e| e.seq).unwrap_or(0)
    }
}
