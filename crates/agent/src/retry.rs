//! Retry policy + taxonomy helpers for model calls (spec 0018a).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use omnicode_providers::{RetryClass, StreamEvent};
use serde_json::{Value, json};

/// Hard retry budget: initial attempt + at most this many retries.
pub const MAX_RETRIES: u32 = 4;
/// Default exponential backoff base.
pub const BASE_DELAY_MS: u64 = 500;
/// Default exponential backoff cap.
pub const MAX_DELAY_MS: u64 = 8_000;

/// Synthetic continuation appended after a post-durable incomplete stream.
pub const CONTINUATION_TEXT: &str = "Your previous response was interrupted mid-stream. Continue exactly where you left off without repeating anything already written.";

/// Retry knobs (defaults pinned; config `[loop_control]` will override in W0-07).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    pub max_retries: u32,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
    pub jitter: bool,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: MAX_RETRIES,
            base_delay_ms: BASE_DELAY_MS,
            max_delay_ms: MAX_DELAY_MS,
            jitter: true,
        }
    }
}

impl RetryPolicy {
    /// Zero-delay policy for deterministic tests (still allows the 4 retries).
    pub fn no_wait() -> Self {
        Self {
            max_retries: MAX_RETRIES,
            base_delay_ms: 0,
            max_delay_ms: 0,
            jitter: false,
        }
    }

    /// Delay before retry `retry_attempt` (1-based): jittered exponential
    /// backoff capped at `max_delay_ms`, raised to the provider's retry delay
    /// when that is longer.
    pub fn delay_ms(&self, retry_attempt: u32, provider_retry_after_ms: Option<u64>) -> u64 {
        let exp = retry_attempt.saturating_sub(1).min(16);
        let raw = self.base_delay_ms.saturating_mul(1u64 << exp);
        let capped = raw.min(self.max_delay_ms);
        let jittered = if self.jitter && capped > 0 {
            // 50..=100% of the capped backoff.
            let factor = 50 + (time_nanos() % 51);
            ((capped as u128 * factor as u128) / 100) as u64
        } else {
            capped
        };
        provider_retry_after_ms.map_or(jittered, |provider| provider.max(jittered))
    }
}

/// True when partial streamed events contain model-visible output.
pub fn has_partial_output(partial: &[StreamEvent]) -> bool {
    partial.iter().any(|event| match event {
        StreamEvent::TextDelta { text } | StreamEvent::ThinkingDelta { text } => !text.is_empty(),
        StreamEvent::ThinkingSignature { signature } => !signature.is_empty(),
        StreamEvent::CompactionItem { .. } | StreamEvent::ToolCall { .. } => true,
        _ => false,
    })
}

/// Durable `retry_scheduled` event payload.
pub fn retry_scheduled_payload(
    attempt: u32,
    at: i64,
    class: RetryClass,
    delay_ms: u64,
    step: usize,
    durable: bool,
) -> Value {
    json!({
        "attempt": attempt,
        "at": at,
        "error_class": class.as_str(),
        "delay_ms": delay_ms,
        "step": step,
        "durable": durable,
    })
}

/// Unix epoch milliseconds (retry `at` timestamps).
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn time_nanos() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.subsec_nanos() as u64)
        .unwrap_or(0)
}

/// Sleep helper (cancel-aware sleeping is done by the turn loop).
pub fn sleep(delay_ms: u64) -> Duration {
    Duration::from_millis(delay_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_is_exponential_jittered_and_respects_provider_delay() {
        let policy = RetryPolicy {
            max_retries: 4,
            base_delay_ms: 100,
            max_delay_ms: 250,
            jitter: false,
        };
        assert_eq!(policy.delay_ms(1, None), 100);
        assert_eq!(policy.delay_ms(2, None), 200);
        assert_eq!(policy.delay_ms(3, None), 250);
        assert_eq!(policy.delay_ms(10, None), 250);
        assert_eq!(policy.delay_ms(1, Some(900)), 900);
        assert_eq!(policy.delay_ms(2, Some(50)), 200);

        let jittered = RetryPolicy {
            jitter: true,
            ..policy
        };
        let delay = jittered.delay_ms(2, None);
        assert!((100..=200).contains(&delay), "jittered delay {delay}");
    }

    #[test]
    fn partial_output_detection() {
        assert!(!has_partial_output(&[]));
        assert!(!has_partial_output(&[StreamEvent::Usage(
            Default::default()
        )]));
        assert!(has_partial_output(&[StreamEvent::TextDelta {
            text: "x".into()
        }]));
    }
}
