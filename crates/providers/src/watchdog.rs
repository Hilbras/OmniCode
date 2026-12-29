//! Stream watchdog configuration (spec 0046b): idle timeout between SSE
//! chunks. A silent stream is aborted with a typed `stream_stalled` error so
//! the key pool/fallback ladder can move on instead of waiting for the
//! transport's full request timeout.

use std::time::Duration;

/// Default no-progress window for streaming provider responses.
pub const DEFAULT_STREAM_IDLE_TIMEOUT_MS: u64 = 120_000;
/// Environment knob for the stream watchdog window.
pub const STREAM_IDLE_TIMEOUT_ENV: &str = "OMNICODE_STREAM_IDLE_TIMEOUT_MS";

/// Effective stream idle timeout in milliseconds (invalid/zero values fall
/// back to the default). Also accepts `OMNICODE_STREAM_WATCHDOG_MS` as a
/// compatibility alias.
pub fn stream_idle_timeout_ms() -> u64 {
    let raw = std::env::var(STREAM_IDLE_TIMEOUT_ENV)
        .ok()
        .or_else(|| std::env::var("OMNICODE_STREAM_WATCHDOG_MS").ok());
    raw.and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_STREAM_IDLE_TIMEOUT_MS)
}

/// Effective stream idle timeout as a `Duration`.
pub fn stream_idle_timeout() -> Duration {
    Duration::from_millis(stream_idle_timeout_ms())
}
