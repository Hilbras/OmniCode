//! `[memory]` configuration: enable switch, store directory and content cap
//! (spec 0022c). Both `[experimental] memory` and `memory.enabled` must be on.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cron::{env_bool, env_nonblank, env_u64};

pub const MEMORY_ENABLED_ENV: &str = "OMNICODE_MEMORY_ENABLED";
pub const MEMORY_DIR_ENV: &str = "OMNICODE_MEMORY_DIR";
pub const MEMORY_MAX_CONTENT_CHARS_ENV: &str = "OMNICODE_MEMORY_MAX_CONTENT_CHARS";
pub const DEFAULT_MAX_CONTENT_CHARS: usize = 4000;
pub const MAX_CONTENT_CHARS_LIMIT: usize = 100_000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct MemorySection {
    /// Enable memory storage/tools/injection (default true; feature gate also applies).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Store directory (default `<home>/memory`; `~/` expands to HOME).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// Maximum memory content length in characters (default 4000, 1..=100000).
    #[serde(
        default,
        alias = "maxContentChars",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_content_chars: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedMemoryConfig {
    pub enabled: bool,
    pub dir: Option<String>,
    pub max_content_chars: usize,
}

impl Default for ResolvedMemoryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            dir: None,
            max_content_chars: DEFAULT_MAX_CONTENT_CHARS,
        }
    }
}

impl MemorySection {
    /// Incremental layer merge: fields set in `other` replace this section's.
    pub fn merge_from(&mut self, other: &MemorySection) {
        if other.enabled.is_some() {
            self.enabled = other.enabled;
        }
        if other.dir.is_some() {
            self.dir = other.dir.clone();
        }
        if other.max_content_chars.is_some() {
            self.max_content_chars = other.max_content_chars;
        }
    }

    /// Resolve with env overrides (env wins), gated by the experimental
    /// feature switch `experimental_memory`. Both switches must be on.
    pub fn resolve(&self, experimental_memory: bool) -> ResolvedMemoryConfig {
        let enabled = experimental_memory
            && env_bool(MEMORY_ENABLED_ENV)
                .or(self.enabled)
                .unwrap_or(true);
        let dir = env_nonblank(MEMORY_DIR_ENV)
            .or_else(|| self.dir.clone().map(|d| d.trim().to_string()))
            .filter(|d| !d.is_empty());
        let configured = env_u64(MEMORY_MAX_CONTENT_CHARS_ENV)
            .and_then(|v| usize::try_from(v).ok())
            .or(self.max_content_chars)
            .filter(|v| (1..=MAX_CONTENT_CHARS_LIMIT).contains(v))
            .unwrap_or(DEFAULT_MAX_CONTENT_CHARS);
        ResolvedMemoryConfig {
            enabled,
            dir,
            max_content_chars: configured,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_aliases_and_unknown_fields() {
        let resolved = MemorySection::default().resolve(true);
        assert!(resolved.enabled);
        assert_eq!(resolved.dir, None);
        assert_eq!(resolved.max_content_chars, DEFAULT_MAX_CONTENT_CHARS);
        assert!(!MemorySection::default().resolve(false).enabled);

        let parsed: MemorySection =
            toml::from_str("enabled = false\ndir = \"custom\"\nmax_content_chars = 1234\n")
                .unwrap();
        assert_eq!(parsed.enabled, Some(false));
        assert_eq!(parsed.dir.as_deref(), Some("custom"));
        assert_eq!(parsed.max_content_chars, Some(1234));
        let alias: MemorySection = toml::from_str("maxContentChars = 900\n").unwrap();
        assert_eq!(alias.max_content_chars, Some(900));
        assert!(toml::from_str::<MemorySection>("bogus = 1\n").is_err());

        // Out-of-range max falls back to the default.
        let out_of_range = MemorySection {
            max_content_chars: Some(0),
            ..Default::default()
        };
        assert_eq!(
            out_of_range.resolve(true).max_content_chars,
            DEFAULT_MAX_CONTENT_CHARS
        );
    }
}
