//! Compaction configuration (old `fullCompaction/configSection.ts`):
//! `[compaction]` table plus `OMNICODE_COMPACTION_*` env overrides.

use std::env;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const COMPACTION_AUTO_ENV: &str = "OMNICODE_COMPACTION_AUTO";
pub const COMPACTION_MODEL_ENV: &str = "OMNICODE_COMPACTION_MODEL";
pub const COMPACTION_KEEP_TOKENS_ENV: &str = "OMNICODE_COMPACTION_KEEP_TOKENS";
pub const COMPACTION_TOOL_OUTPUT_MAX_CHARS_ENV: &str = "OMNICODE_COMPACTION_TOOL_OUTPUT_MAX_CHARS";
pub const COMPACTION_CLEAR_TOOL_RESULTS_ENV: &str = "OMNICODE_COMPACTION_CLEAR_TOOL_RESULTS";

/// `[compaction]` config table. All fields optional so an absent table keeps
/// the old defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CompactionSection {
    /// Auto-compact when the context nears the model window (default true).
    pub auto: Option<bool>,
    /// Optional model alias for the summary call (default: the session model).
    pub model: Option<String>,
    /// Recent-context token budget kept after compaction (default 30000).
    pub keep_tokens: Option<u64>,
    /// Per-tool-output character cap inside recent context (default 4096).
    pub tool_output_max_chars: Option<u64>,
    /// Clear stale tool results before a request (default true).
    pub clear_tool_results: Option<bool>,
}

/// Resolved compaction config (old `ResolvedCompactionConfig`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCompactionConfig {
    pub auto: bool,
    pub model: Option<String>,
    pub keep_tokens: u64,
    pub tool_output_max_chars: u64,
    pub clear_tool_results: bool,
}

impl Default for ResolvedCompactionConfig {
    fn default() -> Self {
        Self {
            auto: true,
            model: None,
            keep_tokens: 30_000,
            tool_output_max_chars: 4_096,
            clear_tool_results: true,
        }
    }
}

impl CompactionSection {
    /// Resolve with old defaults, then apply env overrides (env wins).
    pub fn resolve(&self) -> ResolvedCompactionConfig {
        let mut out = ResolvedCompactionConfig {
            auto: self.auto.unwrap_or(true),
            model: self.model.clone().filter(|m| !m.trim().is_empty()),
            keep_tokens: self.keep_tokens.filter(|v| *v > 0).unwrap_or(30_000),
            tool_output_max_chars: self.tool_output_max_chars.unwrap_or(4_096),
            clear_tool_results: self.clear_tool_results.unwrap_or(true),
        };
        if let Some(v) = env_bool(COMPACTION_AUTO_ENV) {
            out.auto = v;
        }
        if let Some(v) = env_nonblank(COMPACTION_MODEL_ENV) {
            out.model = Some(v);
        }
        if let Some(v) = env_positive_int(COMPACTION_KEEP_TOKENS_ENV) {
            out.keep_tokens = v;
        }
        if let Some(v) = env_nonnegative_int(COMPACTION_TOOL_OUTPUT_MAX_CHARS_ENV) {
            out.tool_output_max_chars = v;
        }
        if let Some(v) = env_bool(COMPACTION_CLEAR_TOOL_RESULTS_ENV) {
            out.clear_tool_results = v;
        }
        out
    }
}

fn env_nonblank(key: &str) -> Option<String> {
    let raw = env::var(key).ok()?;
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn env_bool(key: &str) -> Option<bool> {
    let raw = env::var(key).ok()?;
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn env_positive_int(key: &str) -> Option<u64> {
    let raw = env::var(key).ok()?;
    raw.trim().parse::<u64>().ok().filter(|v| *v > 0)
}

fn env_nonnegative_int(key: &str) -> Option<u64> {
    let raw = env::var(key).ok()?;
    raw.trim().parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_old_section() {
        let r = CompactionSection::default().resolve();
        assert!(r.auto);
        assert_eq!(r.model, None);
        assert_eq!(r.keep_tokens, 30_000);
        assert_eq!(r.tool_output_max_chars, 4_096);
        assert!(r.clear_tool_results);
    }

    #[test]
    fn overrides_each_field_independently() {
        let section = CompactionSection {
            auto: Some(false),
            model: Some("provider/model".into()),
            keep_tokens: Some(4_000),
            tool_output_max_chars: Some(0),
            clear_tool_results: Some(false),
        };
        let r = section.resolve();
        assert!(!r.auto);
        assert_eq!(r.model.as_deref(), Some("provider/model"));
        assert_eq!(r.keep_tokens, 4_000);
        assert_eq!(r.tool_output_max_chars, 0);
        assert!(!r.clear_tool_results);
    }

    #[test]
    fn blank_model_and_zero_keep_fall_back() {
        let section = CompactionSection {
            model: Some("   ".into()),
            keep_tokens: Some(0),
            ..Default::default()
        };
        let r = section.resolve();
        assert_eq!(r.model, None);
        assert_eq!(r.keep_tokens, 30_000);
    }
}
