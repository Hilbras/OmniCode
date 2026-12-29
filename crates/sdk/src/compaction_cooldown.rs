//! Provider-overflow failure cooldown (spec 0045a): durable note-backed
//! cooldown recorded after provider-proven context overflow so automatic
//! compression does not retry in a tight loop.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::errors::SdkResult;
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Payload key on `note` events recording the overflow cooldown.
pub const COOLDOWN_NOTE_KEY: &str = "compaction_cooldown";

/// Durable failure cooldown after a provider-proven context overflow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverflowCooldown {
    pub until_ms: i64,
    pub seconds: u64,
    pub reason: String,
    #[serde(default)]
    pub provider_proven: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Latest cooldown record (active or expired); `None` when cleared.
pub fn latest_overflow_cooldown(events: &[SdkEvent]) -> Option<OverflowCooldown> {
    let mut current: Option<OverflowCooldown> = None;
    for event in events {
        match event.kind.as_str() {
            "compaction_completed" => current = None,
            "note" => {
                let Some(value) = event.payload.get(COOLDOWN_NOTE_KEY) else {
                    continue;
                };
                if value.is_null() {
                    current = None;
                } else if let Ok(cooldown) =
                    serde_json::from_value::<OverflowCooldown>(value.clone())
                {
                    current = Some(cooldown);
                }
            }
            _ => {}
        }
    }
    current
}

/// Active (not expired) provider-overflow failure cooldown at `now_ms`.
pub fn active_overflow_cooldown(events: &[SdkEvent], now_ms: i64) -> Option<OverflowCooldown> {
    latest_overflow_cooldown(events).filter(|cooldown| cooldown.until_ms > now_ms)
}

/// Common provider context-overflow error signatures.
pub fn is_context_overflow_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "context_length_exceeded",
        "context length",
        "context window",
        "maximum context",
        "prompt is too long",
        "input is too long",
        "too many tokens",
        "exceeds the context",
        "reduce the length of the messages",
        "token limit",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Record an overflow failure cooldown note (provider-proven). No-op when the
/// cooldown is disabled (`overflow_cooldown_secs = 0`).
pub fn record_overflow_cooldown(
    handle: &SessionHandle,
    config: &omnicode_config::Config,
    now_ms: i64,
    error: &str,
) -> SdkResult<Option<SdkEvent>> {
    let secs = config.compaction.resolve().overflow_cooldown_secs;
    if secs == 0 {
        return Ok(None);
    }
    let cooldown = OverflowCooldown {
        until_ms: now_ms.saturating_add((secs as i64).saturating_mul(1000)),
        seconds: secs,
        reason: "provider_overflow".into(),
        provider_proven: true,
        error: Some(truncate_chars(error, 500)),
    };
    let event = handle.append_event("note", json!({ COOLDOWN_NOTE_KEY: cooldown }))?;
    Ok(Some(event))
}

/// Clear the overflow cooldown note when one is recorded.
pub fn clear_overflow_cooldown(handle: &SessionHandle) -> SdkResult<Option<SdkEvent>> {
    let events = handle.events()?;
    if latest_overflow_cooldown(&events).is_none() {
        return Ok(None);
    }
    let event = handle.append_event("note", json!({ COOLDOWN_NOTE_KEY: null }))?;
    Ok(Some(event))
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        text.chars().take(max).collect()
    }
}
