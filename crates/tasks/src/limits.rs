//! Pinned task limits and injectable clock seam (spec 0020a).

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Grace period between SIGTERM and SIGKILL.
pub const TERM_GRACE_MS: u64 = 5_000;
/// Inline output preview cap (newest bytes).
pub const OUTPUT_PREVIEW_MAX_BYTES: usize = 32 * 1024;
pub const TASK_LIST_DEFAULT_LIMIT: usize = 20;
pub const TASK_LIST_MAX_LIMIT: usize = 100;
pub const WAIT_FOR_MAX_TIMEOUT_S: u64 = 90;
/// Poll step for timeout watchers using the injected clock.
pub const TIMEOUT_POLL_MS: u64 = 10;

/// Clock seam for task timestamps and timeout deadlines (tests inject a fake clock).
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> i64;
}

#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }
}

pub fn system_clock() -> Arc<dyn Clock> {
    Arc::new(SystemClock)
}

/// Whether an absolute deadline has elapsed at `now_ms`.
pub fn deadline_expired(deadline_ms: Option<i64>, now_ms: i64) -> bool {
    deadline_ms.is_some_and(|deadline| now_ms >= deadline)
}

/// Compute an absolute deadline for a relative timeout using the injected clock.
pub fn deadline_from(now_ms: i64, timeout_ms: Option<u64>) -> Option<i64> {
    timeout_ms.map(|ms| now_ms.saturating_add(ms as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_and_deadline_math() {
        assert_eq!(TERM_GRACE_MS, 5_000);
        assert_eq!(OUTPUT_PREVIEW_MAX_BYTES, 32 * 1024);
        assert_eq!(TASK_LIST_DEFAULT_LIMIT, 20);
        assert_eq!(TASK_LIST_MAX_LIMIT, 100);
        assert_eq!(WAIT_FOR_MAX_TIMEOUT_S, 90);
        let deadline = deadline_from(1_000, Some(500));
        assert_eq!(deadline, Some(1_500));
        assert!(!deadline_expired(deadline, 1_499));
        assert!(deadline_expired(deadline, 1_500));
        assert!(!deadline_expired(None, i64::MAX));
    }
}
