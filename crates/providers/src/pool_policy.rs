//! Credential pool cooldown/backoff policy (spec 0046b).

use crate::error::RetryClass;
use crate::health::DEFAULT_HEALTH_TTL_MS;

pub const DEFAULT_RATE_LIMIT_COOLDOWN_MS: u64 = 30_000;
pub const DEFAULT_SERVER_COOLDOWN_MS: u64 = 10_000;
pub const DEFAULT_AUTH_COOLDOWN_MS: u64 = 300_000;
pub const DEFAULT_RETRY_AFTER_CAP_MS: u64 = 5_000;
pub const DEFAULT_RATE_LIMIT_BACKOFF_BASE_MS: u64 = 1_000;
pub const DEFAULT_RATE_LIMIT_BACKOFF_MAX_MS: u64 = 4_000;
pub const DEFAULT_MAX_RATE_LIMIT_RETRIES: u32 = 1;
const MAX_COOLDOWN_MS: u64 = 300_000;

/// Cooldown/backoff policy for the credential pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolPolicy {
    pub rate_limit_cooldown_ms: u64,
    pub server_cooldown_ms: u64,
    pub auth_cooldown_ms: u64,
    /// Provider-declared retry delays above this are not waited inside a call.
    pub retry_after_cap_ms: u64,
    pub rate_limit_backoff_base_ms: u64,
    pub rate_limit_backoff_max_ms: u64,
    pub max_rate_limit_retries: u32,
    pub health_ttl_ms: u64,
}

impl Default for PoolPolicy {
    fn default() -> Self {
        Self {
            rate_limit_cooldown_ms: DEFAULT_RATE_LIMIT_COOLDOWN_MS,
            server_cooldown_ms: DEFAULT_SERVER_COOLDOWN_MS,
            auth_cooldown_ms: DEFAULT_AUTH_COOLDOWN_MS,
            retry_after_cap_ms: DEFAULT_RETRY_AFTER_CAP_MS,
            rate_limit_backoff_base_ms: DEFAULT_RATE_LIMIT_BACKOFF_BASE_MS,
            rate_limit_backoff_max_ms: DEFAULT_RATE_LIMIT_BACKOFF_MAX_MS,
            max_rate_limit_retries: DEFAULT_MAX_RATE_LIMIT_RETRIES,
            health_ttl_ms: DEFAULT_HEALTH_TTL_MS,
        }
    }
}

impl PoolPolicy {
    /// Build a policy with env overrides (`OMNICODE_RATE_LIMIT_COOLDOWN_MS`,
    /// `OMNICODE_SERVER_COOLDOWN_MS`, `OMNICODE_RETRY_AFTER_CAP_MS`,
    /// `OMNICODE_RATE_LIMIT_BACKOFF_BASE_MS`,
    /// `OMNICODE_RATE_LIMIT_BACKOFF_MAX_MS`). Invalid/zero values keep
    /// defaults.
    pub fn from_env() -> Self {
        let mut policy = Self::default();
        if let Some(v) = env_u64("OMNICODE_RATE_LIMIT_COOLDOWN_MS") {
            policy.rate_limit_cooldown_ms = v;
        }
        if let Some(v) = env_u64("OMNICODE_SERVER_COOLDOWN_MS") {
            policy.server_cooldown_ms = v;
        }
        if let Some(v) = env_u64("OMNICODE_RETRY_AFTER_CAP_MS") {
            policy.retry_after_cap_ms = v;
        }
        if let Some(v) = env_u64("OMNICODE_RATE_LIMIT_BACKOFF_BASE_MS") {
            policy.rate_limit_backoff_base_ms = v;
        }
        if let Some(v) = env_u64("OMNICODE_RATE_LIMIT_BACKOFF_MAX_MS") {
            policy.rate_limit_backoff_max_ms = v;
        }
        policy
    }

    /// Wait in milliseconds before same-key rate-limit retry `retry_number`
    /// (1-based), or `None` when the provider asked for a cooldown longer than
    /// the in-call wait cap.
    pub fn rate_limit_wait_ms(
        &self,
        retry_after_ms: Option<u64>,
        retry_number: u32,
    ) -> Option<u64> {
        if let Some(declared) = retry_after_ms {
            return (declared <= self.retry_after_cap_ms).then_some(declared);
        }
        let exp = retry_number.saturating_sub(1).min(16);
        let delay = self
            .rate_limit_backoff_base_ms
            .saturating_mul(1u64 << exp)
            .min(self.rate_limit_backoff_max_ms);
        Some(delay)
    }

    pub(crate) fn cooldown_for(&self, class: RetryClass, retry_after_ms: Option<u64>) -> u64 {
        let base = match class {
            RetryClass::RateLimit => self.rate_limit_cooldown_ms,
            RetryClass::Auth => self.auth_cooldown_ms,
            RetryClass::ProviderInternal => self.server_cooldown_ms,
            _ => return 0,
        };
        retry_after_ms.unwrap_or(base).min(MAX_COOLDOWN_MS)
    }
}

fn env_u64(name: &str) -> Option<u64> {
    std::env::var(name)
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|value| *value > 0)
}
