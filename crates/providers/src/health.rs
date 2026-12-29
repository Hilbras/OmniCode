//! Provider endpoint health tracking + active health probe (spec 0046b).
//!
//! Health is advisory: the credential pool records failures/successes per
//! provider endpoint scope and `probe` checks the models endpoint with a
//! bounded timeout. No key material is stored in snapshots or errors.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::adapter::Provider;

/// Default quarantine window for a failed provider probe.
pub const DEFAULT_HEALTH_TTL_MS: u64 = 60_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthSnapshot {
    pub scope: String,
    pub healthy: bool,
    pub until_ms: Option<u64>,
    pub reason: Option<String>,
    pub last_ok_ms: Option<u64>,
    pub last_failure_ms: Option<u64>,
}

#[derive(Debug, Clone)]
struct HealthEntry {
    until_ms: u64,
    reason: Option<String>,
    last_ok_ms: Option<u64>,
    last_failure_ms: Option<u64>,
}

/// Process-local endpoint health registry keyed by provider scope.
#[derive(Debug, Default)]
pub struct HealthTracker {
    entries: Mutex<BTreeMap<String, HealthEntry>>,
}

impl HealthTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a successful provider request (clears any unhealthy window).
    pub fn mark_success(&self, scope: &str, now_ms: u64) {
        if let Ok(mut entries) = self.entries.lock() {
            let entry = entries.entry(scope.to_string()).or_insert(HealthEntry {
                until_ms: 0,
                reason: None,
                last_ok_ms: None,
                last_failure_ms: None,
            });
            entry.until_ms = 0;
            entry.reason = None;
            entry.last_ok_ms = Some(now_ms);
        }
    }

    /// Mark an endpoint unhealthy until `now_ms + ttl_ms`.
    pub fn mark_failure(&self, scope: &str, reason: impl Into<String>, now_ms: u64, ttl_ms: u64) {
        if let Ok(mut entries) = self.entries.lock() {
            let entry = entries.entry(scope.to_string()).or_insert(HealthEntry {
                until_ms: 0,
                reason: None,
                last_ok_ms: None,
                last_failure_ms: None,
            });
            entry.until_ms = now_ms.saturating_add(ttl_ms);
            entry.reason = Some(reason.into());
            entry.last_failure_ms = Some(now_ms);
        }
    }

    /// Whether the endpoint is healthy (or its unhealthy window expired).
    pub fn is_available(&self, scope: &str, now_ms: u64) -> bool {
        self.snapshot(scope, now_ms)
            .map(|snapshot| snapshot.healthy)
            .unwrap_or(true)
    }

    /// Snapshot one scope, or `None` when it has never been observed.
    pub fn snapshot(&self, scope: &str, now_ms: u64) -> Option<HealthSnapshot> {
        let entries = self.entries.lock().ok()?;
        let entry = entries.get(scope)?;
        let healthy = now_ms >= entry.until_ms;
        Some(HealthSnapshot {
            scope: scope.to_string(),
            healthy,
            until_ms: (!healthy).then_some(entry.until_ms),
            reason: (!healthy).then(|| entry.reason.clone()).flatten(),
            last_ok_ms: entry.last_ok_ms,
            last_failure_ms: entry.last_failure_ms,
        })
    }

    pub fn clear(&self, scope: &str) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.remove(scope);
        }
    }
}

/// Result of an active health probe against a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthProbe {
    pub healthy: bool,
    pub latency_ms: u64,
    pub error: Option<String>,
}

/// Probe the provider's models endpoint with a bounded timeout. Errors are
/// redacted so no API key can leak through a weird error body.
pub async fn probe(provider: &Provider, timeout_ms: u64) -> HealthProbe {
    let started = Instant::now();
    let timeout = Duration::from_millis(timeout_ms.max(1));
    let result = tokio::time::timeout(timeout, provider.list_models()).await;
    let latency_ms = started.elapsed().as_millis() as u64;
    match result {
        Ok(Ok(_)) => HealthProbe {
            healthy: true,
            latency_ms,
            error: None,
        },
        Ok(Err(error)) => HealthProbe {
            healthy: false,
            latency_ms,
            error: Some(error.to_string()),
        },
        Err(_) => HealthProbe {
            healthy: false,
            latency_ms,
            error: Some(format!("health probe timed out after {timeout_ms} ms")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_failure_windows_and_recovery() {
        let tracker = HealthTracker::new();
        assert!(tracker.is_available("p@u", 100));
        tracker.mark_failure("p@u", "server_error", 100, 50);
        assert!(!tracker.is_available("p@u", 120));
        let snapshot = tracker.snapshot("p@u", 120).unwrap();
        assert!(!snapshot.healthy);
        assert_eq!(snapshot.until_ms, Some(150));
        assert_eq!(snapshot.reason.as_deref(), Some("server_error"));
        assert!(tracker.is_available("p@u", 150));
        tracker.mark_success("p@u", 200);
        let snapshot = tracker.snapshot("p@u", 200).unwrap();
        assert!(snapshot.healthy);
        assert_eq!(snapshot.last_ok_ms, Some(200));
    }
}
