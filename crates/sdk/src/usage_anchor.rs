//! Persistent usage anchor (spec 0045a): provider-reported prompt+completion
//! tokens plus a rough delta of messages appended since the response,
//! identified by a content fingerprint of the priced history prefix.
//!
//! Persisted as `note {usage_anchor: {...}}` on the session wire log so it
//! survives restarts/reloads; cleared by compaction, explicit clear/reset and
//! undo/fork boundaries.

use omnicode_providers::{Message, Usage};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::compaction_core::estimate_tokens_for_messages;
use crate::errors::SdkResult;
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Payload key on `note` events carrying the anchor (object) or clear (null).
pub const USAGE_ANCHOR_KEY: &str = "usage_anchor";

/// Event kinds that clear the anchor (compaction/reset/native compaction, undo, fork).
pub const CLEAR_EVENT_KINDS: &[&str] = &[
    "compaction_applied",
    "compaction_completed",
    "compaction_reset",
    "native_compaction",
    "session_undone",
    "session_forked",
];

/// Persisted usage anchor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageAnchor {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub content_fingerprint: String,
    /// Number of history messages priced by the provider response. The delta
    /// estimate covers `history[message_count..]`.
    #[serde(default)]
    pub message_count: usize,
    pub ts: i64,
}

impl UsageAnchor {
    /// Prompt+completion tokens without any appended delta.
    pub fn base_tokens(&self) -> u64 {
        self.prompt_tokens.saturating_add(self.completion_tokens)
    }
}

/// Stable digest of a provider-visible message prefix (canonical JSON, BLAKE3).
pub fn content_fingerprint(messages: &[Message]) -> String {
    let bytes = serde_json::to_vec(messages).unwrap_or_default();
    blake3::hash(&bytes).to_hex().to_string()
}

/// Build an anchor for the full current `messages` using provider usage.
pub fn anchor_for_history(messages: &[Message], usage: &Usage, ts: i64) -> Option<UsageAnchor> {
    if messages.is_empty() || usage.context_tokens() == 0 {
        return None;
    }
    Some(UsageAnchor {
        prompt_tokens: usage.prompt_tokens(),
        completion_tokens: usage.output_tokens,
        content_fingerprint: content_fingerprint(messages),
        message_count: messages.len(),
        ts,
    })
}

/// Anchored token estimate for `history`: base tokens + rough delta of
/// messages appended after the priced prefix. `None` when the anchor is stale
/// or its fingerprint does not match (fail closed).
pub fn anchor_tokens_for_history(history: &[Message], anchor: &UsageAnchor) -> Option<u64> {
    let count = anchor.message_count;
    if anchor.prompt_tokens == 0
        || count == 0
        || count > history.len()
        || anchor.content_fingerprint.is_empty()
    {
        return None;
    }
    if content_fingerprint(&history[..count]) != anchor.content_fingerprint {
        return None;
    }
    let delta = estimate_tokens_for_messages(&history[count..]);
    Some(anchor.base_tokens().saturating_add(delta))
}

/// Whether `event` resets usage-anchor state.
pub fn is_clear_boundary(event: &SdkEvent) -> bool {
    CLEAR_EVENT_KINDS.contains(&event.kind.as_str())
        || (event.kind == "note"
            && event
                .payload
                .get(USAGE_ANCHOR_KEY)
                .is_some_and(Value::is_null))
}

fn slice_after_clear(events: &[SdkEvent]) -> &[SdkEvent] {
    match events.iter().rposition(is_clear_boundary) {
        Some(index) => &events[index + 1..],
        None => events,
    }
}

/// Latest explicitly persisted anchor note after the last clear boundary.
pub fn persisted_anchor(events: &[SdkEvent]) -> Option<UsageAnchor> {
    for event in slice_after_clear(events).iter().rev() {
        if event.kind != "note" {
            continue;
        }
        let Some(value) = event.payload.get(USAGE_ANCHOR_KEY) else {
            continue;
        };
        if value.is_null() {
            return None;
        }
        return serde_json::from_value::<UsageAnchor>(value.clone())
            .ok()
            .filter(|anchor| {
                anchor.prompt_tokens > 0
                    && anchor.message_count > 0
                    && !anchor.content_fingerprint.is_empty()
            });
    }
    None
}

/// Parse `usage` from an assistant_message payload.
pub fn usage_from_event(event: &SdkEvent) -> Option<Usage> {
    let value = event.payload.get("usage")?;
    if value.is_null() {
        return None;
    }
    serde_json::from_value::<Usage>(value.clone()).ok()
}

/// Derive an anchor from the latest assistant response with usage when no
/// explicit anchor note was persisted (crash between response and note).
pub fn derived_anchor(events: &[SdkEvent]) -> Option<UsageAnchor> {
    let slice = slice_after_clear(events);
    let relative = slice
        .iter()
        .rposition(|event| event.kind == "assistant_message")?;
    let event = &slice[relative];
    let usage = usage_from_event(event)?;
    if usage.context_tokens() == 0 {
        return None;
    }
    let absolute = events.len() - slice.len() + relative;
    let history = crate::runtime_history::history_from_events(&events[..=absolute]);
    anchor_for_history(&history, &usage, event.ts)
}

/// Current anchor: persisted note preferred, else derived from the latest
/// assistant response with usage.
pub fn load_anchor(events: &[SdkEvent]) -> Option<UsageAnchor> {
    persisted_anchor(events).or_else(|| derived_anchor(events))
}

/// Anchored context tokens for the current history (`None` when absent/stale).
/// A persisted anchor is authoritative: when its fingerprint no longer matches
/// the history it fails closed instead of re-deriving a fresh anchor.
pub fn anchored_tokens(events: &[SdkEvent], history: &[Message]) -> Option<u64> {
    if let Some(anchor) = persisted_anchor(events) {
        return anchor_tokens_for_history(history, &anchor);
    }
    let anchor = derived_anchor(events)?;
    anchor_tokens_for_history(history, &anchor)
}

/// Whether the latest assistant response after the last clear boundary
/// omitted usage (heuristic fallback stays active; deferral stops).
pub fn provider_omits_usage(events: &[SdkEvent]) -> bool {
    let slice = slice_after_clear(events);
    let Some(last) = slice
        .iter()
        .rev()
        .find(|event| event.kind == "assistant_message")
    else {
        return false;
    };
    usage_from_event(last).is_none_or(|usage| usage.context_tokens() == 0)
}

/// Last provider real usage (prompt+completion) after the last clear boundary.
pub fn last_real_usage_tokens(events: &[SdkEvent]) -> Option<u64> {
    slice_after_clear(events)
        .iter()
        .rev()
        .filter(|event| event.kind == "assistant_message")
        .filter_map(usage_from_event)
        .map(|usage| usage.context_tokens())
        .find(|tokens| *tokens > 0)
}

/// True right after a compaction when no assistant response has re-anchored
/// usage yet (the last real reading is stale).
pub fn awaiting_real_usage_after_compaction(events: &[SdkEvent]) -> bool {
    let Some(index) = events.iter().rposition(|event| {
        matches!(
            event.kind.as_str(),
            "compaction_applied" | "native_compaction" | "compaction_reset"
        )
    }) else {
        return false;
    };
    !events[index + 1..]
        .iter()
        .any(|event| event.kind == "assistant_message")
}

/// Persist an anchor note from the latest assistant response with usage.
/// Returns the appended note event when the anchor changed.
pub fn persist_from_events(handle: &SessionHandle) -> SdkResult<Option<SdkEvent>> {
    let events = handle.events()?;
    let slice = slice_after_clear(&events);
    let Some(relative) = slice
        .iter()
        .rposition(|event| event.kind == "assistant_message")
    else {
        return Ok(None);
    };
    let absolute = events.len() - slice.len() + relative;
    let event = &events[absolute];
    let Some(usage) = usage_from_event(event) else {
        return Ok(None);
    };
    if usage.context_tokens() == 0 {
        return Ok(None);
    }
    let history = crate::runtime_history::history_from_events(&events[..=absolute]);
    let Some(anchor) = anchor_for_history(&history, &usage, event.ts) else {
        return Ok(None);
    };
    if let Some(existing) = persisted_anchor(&events)
        && existing.prompt_tokens == anchor.prompt_tokens
        && existing.completion_tokens == anchor.completion_tokens
        && existing.content_fingerprint == anchor.content_fingerprint
        && existing.message_count == anchor.message_count
    {
        return Ok(None);
    }
    let event = handle.append_event("note", json!({ USAGE_ANCHOR_KEY: anchor }))?;
    Ok(Some(event))
}

/// Explicitly clear the usage anchor (reset/native compaction path).
pub fn clear_usage_anchor(handle: &SessionHandle) -> SdkResult<SdkEvent> {
    handle.append_event("note", json!({ USAGE_ANCHOR_KEY: null }))
}

impl SessionHandle {
    /// Current persisted/derived usage anchor, if any.
    pub fn usage_anchor(&self) -> SdkResult<Option<UsageAnchor>> {
        let events = self.events()?;
        Ok(load_anchor(&events))
    }
}
