//! `[subagent]` configuration: timeouts, delegation limits and controls (spec 0019b/c).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Default subagent timeout: 2 hours.
pub const DEFAULT_SUBAGENT_TIMEOUT_MS: u64 = 7_200_000;
pub const DEFAULT_MAX_CONCURRENT_CHILDREN: usize = 10;
pub const DEFAULT_MAX_SPAWN_DEPTH: u32 = 1;
/// Environment override for `[subagent].timeout_ms`.
pub const SUBAGENT_TIMEOUT_ENV: &str = "OMNICODE_SUBAGENT_TIMEOUT_MS";
pub const MAX_CONCURRENT_ENV: &str = "OMNICODE_SUBAGENT_MAX_CONCURRENT_CHILDREN";
pub const MAX_SPAWN_DEPTH_ENV: &str = "OMNICODE_SUBAGENT_MAX_SPAWN_DEPTH";
pub const ORCHESTRATOR_ENABLED_ENV: &str = "OMNICODE_SUBAGENT_ORCHESTRATOR_ENABLED";
pub const AUTO_RESUME_ENV: &str = "OMNICODE_SUBAGENT_AUTO_RESUME";

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SubagentSection {
    /// Subagent timeout in milliseconds (`0` disables the timeout). Unset
    /// defaults to 2 hours, or none in print mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// Maximum concurrent child agents (default 10, floor 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrent_children: Option<usize>,
    /// Maximum spawn depth below the top-level agent (default 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_spawn_depth: Option<u32>,
    /// Kill switch forcing every child to `leaf` (default true).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orchestrator_enabled: Option<bool>,
    /// Opt-in automatic resume of failed children (default false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_resume: Option<bool>,
}

fn env_u64(name: &str) -> Option<u64> {
    std::env::var(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .and_then(|v| v.trim().parse::<u64>().ok())
}

fn env_bool(name: &str) -> Option<bool> {
    let raw = std::env::var(name).ok()?;
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

impl SubagentSection {
    /// Effective timeout in milliseconds; `None` means no timeout.
    /// Precedence: env > configured value; then default 2 h (none in print).
    pub fn resolve_timeout_ms(&self, print_mode: bool) -> Option<u64> {
        let raw = env_u64(SUBAGENT_TIMEOUT_ENV).or(self.timeout_ms);
        match raw {
            Some(0) => None,
            Some(ms) => Some(ms),
            None if print_mode => None,
            None => Some(DEFAULT_SUBAGENT_TIMEOUT_MS),
        }
    }

    pub fn resolve_max_concurrent_children(&self) -> usize {
        let raw = env_u64(MAX_CONCURRENT_ENV)
            .map(|v| v as usize)
            .or(self.max_concurrent_children)
            .unwrap_or(DEFAULT_MAX_CONCURRENT_CHILDREN);
        raw.max(1)
    }

    pub fn resolve_max_spawn_depth(&self) -> u32 {
        let raw = env_u64(MAX_SPAWN_DEPTH_ENV)
            .map(|v| v.min(u32::MAX as u64) as u32)
            .or(self.max_spawn_depth)
            .unwrap_or(DEFAULT_MAX_SPAWN_DEPTH);
        raw.max(1)
    }

    pub fn resolve_orchestrator_enabled(&self) -> bool {
        env_bool(ORCHESTRATOR_ENABLED_ENV)
            .or(self.orchestrator_enabled)
            .unwrap_or(true)
    }

    pub fn resolve_auto_resume(&self) -> bool {
        env_bool(AUTO_RESUME_ENV)
            .or(self.auto_resume)
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_default_none_print_and_limits() {
        let empty = SubagentSection::default();
        if std::env::var(SUBAGENT_TIMEOUT_ENV).is_err() {
            assert_eq!(
                empty.resolve_timeout_ms(false),
                Some(DEFAULT_SUBAGENT_TIMEOUT_MS)
            );
            assert_eq!(empty.resolve_timeout_ms(true), None);
        }
        let zero = SubagentSection {
            timeout_ms: Some(0),
            ..SubagentSection::default()
        };
        assert_eq!(zero.resolve_timeout_ms(false), None);
        let custom = SubagentSection {
            timeout_ms: Some(1234),
            ..SubagentSection::default()
        };
        assert_eq!(custom.resolve_timeout_ms(true), Some(1234));
        assert_eq!(empty.resolve_max_concurrent_children(), 10);
        assert_eq!(empty.resolve_max_spawn_depth(), 1);
        assert!(empty.resolve_orchestrator_enabled());
        assert!(!empty.resolve_auto_resume());
        let tuned = SubagentSection {
            max_concurrent_children: Some(0),
            max_spawn_depth: Some(0),
            orchestrator_enabled: Some(false),
            auto_resume: Some(true),
            timeout_ms: None,
        };
        assert_eq!(tuned.resolve_max_concurrent_children(), 1);
        assert_eq!(tuned.resolve_max_spawn_depth(), 1);
        assert!(!tuned.resolve_orchestrator_enabled());
        assert!(tuned.resolve_auto_resume());
        assert!(toml::from_str::<SubagentSection>("bogus = 1\n").is_err());
    }
}
