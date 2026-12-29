//! Compaction configuration (old `fullCompaction/configSection.ts`):
//! `[compaction]` table plus `OMNICODE_COMPACTION_*` env overrides.
//! Spec 0045a adds usage-anchor/dual-layer threshold knobs.

use std::collections::BTreeMap;
use std::env;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const COMPACTION_AUTO_ENV: &str = "OMNICODE_COMPACTION_AUTO";
pub const COMPACTION_MODEL_ENV: &str = "OMNICODE_COMPACTION_MODEL";
pub const COMPACTION_KEEP_TOKENS_ENV: &str = "OMNICODE_COMPACTION_KEEP_TOKENS";
pub const COMPACTION_TOOL_OUTPUT_MAX_CHARS_ENV: &str = "OMNICODE_COMPACTION_TOOL_OUTPUT_MAX_CHARS";
pub const COMPACTION_CLEAR_TOOL_RESULTS_ENV: &str = "OMNICODE_COMPACTION_CLEAR_TOOL_RESULTS";
pub const COMPACTION_TRIGGER_RATIO_ENV: &str = "OMNICODE_COMPACTION_TRIGGER_RATIO";
pub const COMPACTION_HYGIENE_RATIO_ENV: &str = "OMNICODE_COMPACTION_HYGIENE_RATIO";

/// Default agent compressor trigger ratio (50%).
pub const DEFAULT_TRIGGER_RATIO: f64 = 0.50;
/// Default gateway/session hygiene safety-net ratio (85%).
pub const DEFAULT_HYGIENE_RATIO: f64 = 0.85;
/// Protect the first N messages from automatic compression boundaries.
pub const DEFAULT_PROTECT_FIRST: usize = 3;
/// Protect the last N messages from automatic compression boundaries.
pub const DEFAULT_PROTECT_LAST: usize = 20;
/// Minimum context floor in tokens for trigger math.
pub const DEFAULT_MIN_CONTEXT: u64 = 64_000;
/// Failure cooldown after a provider-proven context overflow (seconds).
pub const DEFAULT_OVERFLOW_COOLDOWN_SECS: u64 = 300;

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
    /// Agent compressor trigger ratio (default 0.50; per-model overrides in
    /// `models`).
    pub trigger_ratio: Option<f64>,
    /// Gateway/session hygiene safety-net ratio (default 0.85).
    pub hygiene_ratio: Option<f64>,
    /// Per-model trigger overrides: key is a model substring, optionally
    /// provider-scoped as `"provider:substring"`. Longest match wins; a
    /// provider-scoped key breaks ties.
    pub models: BTreeMap<String, f64>,
    /// Protected head message count for compression boundaries (default 3).
    pub protect_first: Option<usize>,
    /// Protected tail message count for compression boundaries (default 20).
    pub protect_last: Option<usize>,
    /// Minimum context floor in tokens (default 64000).
    pub min_context: Option<u64>,
    /// Failure cooldown after provider-proven context overflow, seconds
    /// (default 300; 0 disables).
    pub overflow_cooldown_secs: Option<u64>,
}

/// Resolved compaction config (old `ResolvedCompactionConfig`).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedCompactionConfig {
    pub auto: bool,
    pub model: Option<String>,
    pub keep_tokens: u64,
    pub tool_output_max_chars: u64,
    pub clear_tool_results: bool,
    pub trigger_ratio: f64,
    pub hygiene_ratio: f64,
    pub model_thresholds: BTreeMap<String, f64>,
    pub protect_first: usize,
    pub protect_last: usize,
    pub min_context: u64,
    pub overflow_cooldown_secs: u64,
}

impl Default for ResolvedCompactionConfig {
    fn default() -> Self {
        Self {
            auto: true,
            model: None,
            keep_tokens: 30_000,
            tool_output_max_chars: 4_096,
            clear_tool_results: true,
            trigger_ratio: DEFAULT_TRIGGER_RATIO,
            hygiene_ratio: DEFAULT_HYGIENE_RATIO,
            model_thresholds: BTreeMap::new(),
            protect_first: DEFAULT_PROTECT_FIRST,
            protect_last: DEFAULT_PROTECT_LAST,
            min_context: DEFAULT_MIN_CONTEXT,
            overflow_cooldown_secs: DEFAULT_OVERFLOW_COOLDOWN_SECS,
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
            trigger_ratio: ratio_or(self.trigger_ratio, DEFAULT_TRIGGER_RATIO),
            hygiene_ratio: ratio_or(self.hygiene_ratio, DEFAULT_HYGIENE_RATIO),
            model_thresholds: self
                .models
                .iter()
                .filter(|(key, ratio)| !key.trim().is_empty() && valid_ratio(**ratio))
                .map(|(key, ratio)| (key.clone(), *ratio))
                .collect(),
            protect_first: self.protect_first.unwrap_or(DEFAULT_PROTECT_FIRST),
            protect_last: self.protect_last.unwrap_or(DEFAULT_PROTECT_LAST),
            min_context: self
                .min_context
                .filter(|v| *v > 0)
                .unwrap_or(DEFAULT_MIN_CONTEXT),
            overflow_cooldown_secs: self
                .overflow_cooldown_secs
                .unwrap_or(DEFAULT_OVERFLOW_COOLDOWN_SECS),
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
        if let Some(v) = env_ratio(COMPACTION_TRIGGER_RATIO_ENV) {
            out.trigger_ratio = v;
        }
        if let Some(v) = env_ratio(COMPACTION_HYGIENE_RATIO_ENV) {
            out.hygiene_ratio = v;
        }
        out
    }
}

fn valid_ratio(ratio: f64) -> bool {
    ratio.is_finite() && ratio > 0.0 && ratio <= 1.0
}

fn ratio_or(raw: Option<f64>, default: f64) -> f64 {
    raw.filter(|r| valid_ratio(*r)).unwrap_or(default)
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

fn env_ratio(key: &str) -> Option<f64> {
    let raw = env::var(key).ok()?;
    let value = raw.trim().parse::<f64>().ok()?;
    valid_ratio(value).then_some(value)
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
        assert_eq!(r.trigger_ratio, DEFAULT_TRIGGER_RATIO);
        assert_eq!(r.hygiene_ratio, DEFAULT_HYGIENE_RATIO);
        assert_eq!(r.protect_first, DEFAULT_PROTECT_FIRST);
        assert_eq!(r.protect_last, DEFAULT_PROTECT_LAST);
        assert_eq!(r.min_context, DEFAULT_MIN_CONTEXT);
        assert_eq!(r.overflow_cooldown_secs, DEFAULT_OVERFLOW_COOLDOWN_SECS);
        assert!(r.model_thresholds.is_empty());
    }

    #[test]
    fn overrides_each_field_independently() {
        let section = CompactionSection {
            auto: Some(false),
            model: Some("provider/model".into()),
            keep_tokens: Some(4_000),
            tool_output_max_chars: Some(0),
            clear_tool_results: Some(false),
            trigger_ratio: Some(0.4),
            hygiene_ratio: Some(0.9),
            models: BTreeMap::from([
                ("local:test-model".into(), 0.6),
                ("test".into(), 0.3),
                ("bad".into(), 2.0),
            ]),
            protect_first: Some(5),
            protect_last: Some(30),
            min_context: Some(32_000),
            overflow_cooldown_secs: Some(60),
        };
        let r = section.resolve();
        assert!(!r.auto);
        assert_eq!(r.model.as_deref(), Some("provider/model"));
        assert_eq!(r.keep_tokens, 4_000);
        assert_eq!(r.tool_output_max_chars, 0);
        assert!(!r.clear_tool_results);
        assert_eq!(r.trigger_ratio, 0.4);
        assert_eq!(r.hygiene_ratio, 0.9);
        assert_eq!(r.model_thresholds.get("local:test-model"), Some(&0.6));
        assert_eq!(r.model_thresholds.get("test"), Some(&0.3));
        assert!(!r.model_thresholds.contains_key("bad"));
        assert_eq!(r.protect_first, 5);
        assert_eq!(r.protect_last, 30);
        assert_eq!(r.min_context, 32_000);
        assert_eq!(r.overflow_cooldown_secs, 60);
    }

    #[test]
    fn blank_model_zero_keep_and_invalid_ratios_fall_back() {
        let section = CompactionSection {
            model: Some("   ".into()),
            keep_tokens: Some(0),
            trigger_ratio: Some(0.0),
            hygiene_ratio: Some(1.5),
            min_context: Some(0),
            ..Default::default()
        };
        let r = section.resolve();
        assert_eq!(r.model, None);
        assert_eq!(r.keep_tokens, 30_000);
        assert_eq!(r.trigger_ratio, DEFAULT_TRIGGER_RATIO);
        assert_eq!(r.hygiene_ratio, DEFAULT_HYGIENE_RATIO);
        assert_eq!(r.min_context, DEFAULT_MIN_CONTEXT);
    }
}

#[cfg(test)]
mod parse_tests {
    #[test]
    fn parses_ratios_per_model_overrides_and_cooldown_from_toml() {
        let cfg = crate::parse_toml(
            r#"
[compaction]
trigger_ratio = 0.45
hygiene_ratio = 0.9
protect_first = 2
protect_last = 10
min_context = 32000
overflow_cooldown_secs = 120

[compaction.models]
"local:test-model" = 0.6
"gpt" = 0.4
"#,
        )
        .unwrap();
        let r = cfg.compaction.resolve();
        assert_eq!(r.trigger_ratio, 0.45);
        assert_eq!(r.hygiene_ratio, 0.9);
        assert_eq!(r.protect_first, 2);
        assert_eq!(r.protect_last, 10);
        assert_eq!(r.min_context, 32_000);
        assert_eq!(r.overflow_cooldown_secs, 120);
        assert_eq!(r.model_thresholds.get("local:test-model"), Some(&0.6));
        assert_eq!(r.model_thresholds.get("gpt"), Some(&0.4));
    }
}
