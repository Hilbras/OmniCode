//! `[swarm]` configuration: timeout and optional concurrency cap (spec 0038b).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Default per-subagent swarm timeout: 2 hours.
pub const DEFAULT_SWARM_TIMEOUT_MS: u64 = 7_200_000;
/// Maximum subagents accepted by one `AgentSwarm` call.
pub const MAX_AGENT_SWARM_SUBAGENTS: usize = 128;
pub const SWARM_TIMEOUT_ENV: &str = "OMNICODE_SWARM_TIMEOUT_MS";
pub const SWARM_MAX_CONCURRENCY_ENV: &str = "OMNICODE_AGENT_SWARM_MAX_CONCURRENCY";

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SwarmSection {
    /// Per-subagent timeout in milliseconds (`0` disables it). Unset defaults
    /// to 2 hours, or none in print mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// Optional cap on concurrent swarm subagents (unset = old ramp 5 + 1/700ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrency: Option<usize>,
}

fn env_u64(name: &str) -> Option<u64> {
    std::env::var(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .and_then(|v| v.trim().parse::<u64>().ok())
}

/// Parse a positive integer concurrency env value (invalid fails fast).
pub fn parse_max_concurrency(raw: &str) -> Result<usize, String> {
    let trimmed = raw.trim();
    let parsed = trimmed
        .parse::<i64>()
        .map_err(|_| invalid_concurrency(raw))?;
    if parsed <= 0 {
        return Err(invalid_concurrency(raw));
    }
    Ok(parsed as usize)
}

fn invalid_concurrency(raw: &str) -> String {
    format!("{SWARM_MAX_CONCURRENCY_ENV} must be a positive integer, got {raw:?}.")
}

impl SwarmSection {
    /// Effective per-subagent timeout; `None` means no timeout.
    pub fn resolve_timeout_ms(&self, print_mode: bool) -> Option<u64> {
        let raw = env_u64(SWARM_TIMEOUT_ENV).or(self.timeout_ms);
        match raw {
            Some(0) => None,
            Some(ms) => Some(ms),
            None if print_mode => None,
            None => Some(DEFAULT_SWARM_TIMEOUT_MS),
        }
    }

    /// Effective concurrency cap; env is validated strictly so invalid values
    /// fail fast instead of silently falling back to the ramp.
    pub fn resolve_max_concurrency(&self) -> Result<Option<usize>, String> {
        match std::env::var(SWARM_MAX_CONCURRENCY_ENV) {
            Ok(raw) if !raw.trim().is_empty() => Ok(Some(parse_max_concurrency(&raw)?)),
            _ => Ok(self.max_concurrency.filter(|value| *value > 0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeout_defaults_print_and_zero() {
        let empty = SwarmSection::default();
        if std::env::var(SWARM_TIMEOUT_ENV).is_err() {
            assert_eq!(
                empty.resolve_timeout_ms(false),
                Some(DEFAULT_SWARM_TIMEOUT_MS)
            );
            assert_eq!(empty.resolve_timeout_ms(true), None);
        }
        let zero = SwarmSection {
            timeout_ms: Some(0),
            ..SwarmSection::default()
        };
        assert_eq!(zero.resolve_timeout_ms(false), None);
        let custom = SwarmSection {
            timeout_ms: Some(1234),
            ..SwarmSection::default()
        };
        assert_eq!(custom.resolve_timeout_ms(false), Some(1234));
    }

    #[test]
    fn concurrency_env_validation() {
        assert_eq!(parse_max_concurrency("5").unwrap(), 5);
        assert!(parse_max_concurrency("0").is_err());
        assert!(parse_max_concurrency("-1").is_err());
        assert!(parse_max_concurrency("abc").is_err());
        let configured = SwarmSection {
            max_concurrency: Some(4),
            ..SwarmSection::default()
        };
        if std::env::var(SWARM_MAX_CONCURRENCY_ENV).is_err() {
            assert_eq!(configured.resolve_max_concurrency().unwrap(), Some(4));
            assert!(toml::from_str::<SwarmSection>("bogus = 1\n").is_err());
        }
    }
}
