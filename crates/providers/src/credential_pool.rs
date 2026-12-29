//! Per-provider credential pool state (spec 0046b): ordered API keys with
//! rotation, per-key cooldown on rate-limit/server/auth failures, rate-limit
//! backoff helpers and redacted snapshots. No key value is ever included in
//! Debug output, snapshots or errors.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Mutex, OnceLock};

use crate::error::RetryClass;
use crate::health::{HealthSnapshot, HealthTracker};

pub use crate::pool_policy::{
    DEFAULT_AUTH_COOLDOWN_MS, DEFAULT_MAX_RATE_LIMIT_RETRIES, DEFAULT_RATE_LIMIT_BACKOFF_BASE_MS,
    DEFAULT_RATE_LIMIT_BACKOFF_MAX_MS, DEFAULT_RATE_LIMIT_COOLDOWN_MS, DEFAULT_RETRY_AFTER_CAP_MS,
    DEFAULT_SERVER_COOLDOWN_MS, PoolPolicy,
};

/// Stable public key identity (no raw key material).
pub fn key_id(scope: &str, key: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in scope.as_bytes().iter().chain(key.as_bytes()) {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("key-{hash:016x}")
}

/// Pool scope for a provider endpoint (`provider@base_url`).
pub fn scope_key(provider_id: &str, base_url: &str) -> String {
    format!("{provider_id}@{}", base_url.trim_end_matches('/'))
}

/// One selected credential. Debug redacts the key.
#[derive(Clone)]
pub struct PoolKey {
    pub id: String,
    pub index: usize,
    key: String,
}

impl PoolKey {
    pub fn key(&self) -> &str {
        &self.key
    }
}

impl fmt::Debug for PoolKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PoolKey")
            .field("id", &self.id)
            .field("index", &self.index)
            .field("key", &"<redacted>")
            .finish()
    }
}

/// Outcome of one pool selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    Key(PoolKey),
    /// No keys configured for this scope (anonymous/no-auth provider).
    NoKeys,
    /// Every key is cooling down; the optional value is the earliest wait.
    Exhausted {
        retry_after_ms: Option<u64>,
    },
}

impl PartialEq for PoolKey {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.index == other.index && self.key == other.key
    }
}
impl Eq for PoolKey {}

#[derive(Clone)]
struct KeyState {
    key: String,
    id: String,
    cooldown_until_ms: u64,
    failures: u32,
    last_ok_ms: Option<u64>,
    last_failure_ms: Option<u64>,
}

impl fmt::Debug for KeyState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyState")
            .field("key", &"<redacted>")
            .field("id", &self.id)
            .field("cooldown_until_ms", &self.cooldown_until_ms)
            .field("failures", &self.failures)
            .finish()
    }
}

#[derive(Debug, Default)]
struct PoolState {
    by_scope: BTreeMap<String, Vec<KeyState>>,
    /// Round-robin cursor per `(provider scope, call scope)` so aux tasks and
    /// children rotate independently through the shared key pool.
    cursors: BTreeMap<String, BTreeMap<String, usize>>,
}

/// Redacted per-key state for diagnostics/tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeySnapshot {
    pub id: String,
    pub index: usize,
    pub available: bool,
    pub cooldown_remaining_ms: u64,
    pub failures: u32,
    pub last_ok_ms: Option<u64>,
    pub last_failure_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolSnapshot {
    pub scope: String,
    pub keys: Vec<KeySnapshot>,
    pub health: Option<HealthSnapshot>,
}

/// Process-local credential pool shared by all providers.
#[derive(Debug)]
pub struct CredentialPool {
    policy: PoolPolicy,
    state: Mutex<PoolState>,
    health: HealthTracker,
}

impl Default for CredentialPool {
    fn default() -> Self {
        Self::new(PoolPolicy::from_env())
    }
}

impl CredentialPool {
    pub fn new(policy: PoolPolicy) -> Self {
        Self {
            policy,
            state: Mutex::new(PoolState::default()),
            health: HealthTracker::new(),
        }
    }

    pub fn policy(&self) -> PoolPolicy {
        self.policy
    }

    /// Sync the ordered key list for one provider scope while preserving
    /// cooldown/failure state for keys that remain present.
    pub fn sync_keys(&self, scope: &str, keys: &[String]) {
        let mut cleaned: Vec<String> = Vec::new();
        for key in keys {
            let trimmed = key.trim();
            if !trimmed.is_empty() && !cleaned.iter().any(|existing| existing == trimmed) {
                cleaned.push(trimmed.to_string());
            }
        }
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let existing = state.by_scope.remove(scope).unwrap_or_default();
        let next = cleaned
            .into_iter()
            .map(|key| {
                existing
                    .iter()
                    .find(|entry| entry.key == key)
                    .cloned()
                    .unwrap_or_else(|| KeyState {
                        id: key_id(scope, &key),
                        key,
                        cooldown_until_ms: 0,
                        failures: 0,
                        last_ok_ms: None,
                        last_failure_ms: None,
                    })
            })
            .collect();
        state.by_scope.insert(scope.to_string(), next);
    }

    /// Select the next available key for `scope`, round-robin per `call_scope`
    /// (aux task or child) so each caller kind rotates through the shared pool.
    pub fn select_for(&self, scope: &str, call_scope: &str, now_ms: u64) -> Selection {
        let Ok(mut state) = self.state.lock() else {
            return Selection::NoKeys;
        };
        let call_scope = if call_scope.trim().is_empty() {
            "default"
        } else {
            call_scope
        };
        let cursor = state
            .cursors
            .get(scope)
            .and_then(|map| map.get(call_scope))
            .copied()
            .unwrap_or(0);
        let Some(keys) = state.by_scope.get(scope) else {
            return Selection::NoKeys;
        };
        if keys.is_empty() {
            return Selection::NoKeys;
        }
        let len = keys.len();
        let start = cursor % len;
        let mut earliest: Option<u64> = None;
        for offset in 0..len {
            let index = (start + offset) % len;
            let key = &keys[index];
            if key.cooldown_until_ms <= now_ms {
                let selected = PoolKey {
                    id: key.id.clone(),
                    index,
                    key: key.key.clone(),
                };
                let next_cursor = (index + 1) % len;
                state
                    .cursors
                    .entry(scope.to_string())
                    .or_default()
                    .insert(call_scope.to_string(), next_cursor);
                return Selection::Key(selected);
            }
            let remaining = key.cooldown_until_ms.saturating_sub(now_ms);
            earliest = Some(earliest.map_or(remaining, |current| current.min(remaining)));
        }
        Selection::Exhausted {
            retry_after_ms: earliest,
        }
    }

    /// Record a key failure (sets a cooldown for 429/5xx/auth classes) and
    /// return the applied cooldown in milliseconds.
    pub fn record_failure(
        &self,
        scope: &str,
        id: &str,
        class: RetryClass,
        retry_after_ms: Option<u64>,
        now_ms: u64,
    ) -> u64 {
        let cooldown_ms = self.policy.cooldown_for(class, retry_after_ms);
        if let Ok(mut state) = self.state.lock()
            && let Some(key) = state
                .by_scope
                .get_mut(scope)
                .and_then(|keys| keys.iter_mut().find(|entry| entry.id == id))
        {
            key.failures = key.failures.saturating_add(1);
            key.last_failure_ms = Some(now_ms);
            if cooldown_ms > 0 {
                key.cooldown_until_ms = now_ms.saturating_add(cooldown_ms);
            }
        }
        cooldown_ms
    }

    /// Record a key success (clears cooldown/failure state).
    pub fn record_success(&self, scope: &str, id: &str, now_ms: u64) {
        if let Ok(mut state) = self.state.lock()
            && let Some(key) = state
                .by_scope
                .get_mut(scope)
                .and_then(|keys| keys.iter_mut().find(|entry| entry.id == id))
        {
            key.cooldown_until_ms = 0;
            key.failures = 0;
            key.last_ok_ms = Some(now_ms);
        }
    }

    /// Number of keys currently not cooling down.
    pub fn available_count(&self, scope: &str, now_ms: u64) -> usize {
        let Ok(state) = self.state.lock() else {
            return 0;
        };
        state
            .by_scope
            .get(scope)
            .map(|keys| {
                keys.iter()
                    .filter(|key| key.cooldown_until_ms <= now_ms)
                    .count()
            })
            .unwrap_or(0)
    }

    /// Earliest remaining cooldown across the scope's keys.
    pub fn min_cooldown_remaining(&self, scope: &str, now_ms: u64) -> Option<u64> {
        let Ok(state) = self.state.lock() else {
            return None;
        };
        state.by_scope.get(scope).and_then(|keys| {
            keys.iter()
                .filter(|key| key.cooldown_until_ms > now_ms)
                .map(|key| key.cooldown_until_ms.saturating_sub(now_ms))
                .min()
        })
    }

    /// Redacted snapshot of one pool scope plus its endpoint health.
    pub fn snapshot(&self, scope: &str, now_ms: u64) -> PoolSnapshot {
        let keys = self
            .state
            .lock()
            .ok()
            .and_then(|state| state.by_scope.get(scope).cloned())
            .unwrap_or_default();
        let keys = keys
            .iter()
            .enumerate()
            .map(|(index, key)| KeySnapshot {
                id: key.id.clone(),
                index,
                available: key.cooldown_until_ms <= now_ms,
                cooldown_remaining_ms: key.cooldown_until_ms.saturating_sub(now_ms),
                failures: key.failures,
                last_ok_ms: key.last_ok_ms,
                last_failure_ms: key.last_failure_ms,
            })
            .collect();
        PoolSnapshot {
            scope: scope.to_string(),
            keys,
            health: self.health.snapshot(scope, now_ms),
        }
    }

    pub fn mark_provider_success(&self, scope: &str, now_ms: u64) {
        self.health.mark_success(scope, now_ms);
    }

    pub fn mark_provider_failure(&self, scope: &str, reason: impl Into<String>, now_ms: u64) {
        self.health
            .mark_failure(scope, reason, now_ms, self.policy.health_ttl_ms);
    }

    pub fn health(&self, scope: &str, now_ms: u64) -> Option<HealthSnapshot> {
        self.health.snapshot(scope, now_ms)
    }

    /// Clear all state for a scope (tests / provider removal).
    pub fn reset_scope(&self, scope: &str) {
        if let Ok(mut state) = self.state.lock() {
            state.by_scope.remove(scope);
            state.cursors.remove(scope);
        }
        self.health.clear(scope);
    }
}

/// Process-wide shared credential pool.
pub fn global_pool() -> &'static CredentialPool {
    static POOL: OnceLock<CredentialPool> = OnceLock::new();
    POOL.get_or_init(CredentialPool::default)
}

/// Current unix time in milliseconds for pool/health bookkeeping.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}
