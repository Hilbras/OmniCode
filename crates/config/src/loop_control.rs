//! `[loop_control]` configuration (spec 0018b): loop-guard limits, retry
//! policy and output cap with non-blank env overrides.

use std::env;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_STEPS_ENV: &str = "OMNICODE_MAX_STEPS";
pub const RETRY_MAX_RETRIES_ENV: &str = "OMNICODE_RETRY_MAX_RETRIES";
pub const RETRY_BASE_DELAY_MS_ENV: &str = "OMNICODE_RETRY_BASE_DELAY_MS";
pub const RETRY_MAX_DELAY_MS_ENV: &str = "OMNICODE_RETRY_MAX_DELAY_MS";
pub const RETRY_JITTER_ENV: &str = "OMNICODE_RETRY_JITTER";
pub const STALL_GUARD_ENV: &str = "OMNICODE_STALL_GUARD";
pub const STALL_CAP_ENV: &str = "OMNICODE_STALL_CAP";
pub const REPEAT_BREAKER_ENV: &str = "OMNICODE_REPEAT_BREAKER";
pub const REPEAT_REMINDER_CAP_ENV: &str = "OMNICODE_REPEAT_REMINDER_CAP";
pub const REPEAT_HARD_CAP_ENV: &str = "OMNICODE_REPEAT_HARD_CAP";
pub const TEXT_LOOP_BREAKER_ENV: &str = "OMNICODE_TEXT_LOOP_BREAKER";
pub const TEXT_LOOP_WINDOW_ENV: &str = "OMNICODE_TEXT_LOOP_WINDOW";
pub const TEXT_LOOP_REMINDER_CAP_ENV: &str = "OMNICODE_TEXT_LOOP_REMINDER_CAP";
pub const TEXT_LOOP_HARD_CAP_ENV: &str = "OMNICODE_TEXT_LOOP_HARD_CAP";
pub const MAX_OUTPUT_TOKENS_ENV: &str = "OMNICODE_MAX_OUTPUT_TOKENS";

/// Pinned default loop limits (mirrored in `crates/agent/src/limits.rs`).
pub const DEFAULT_MAX_STEPS: usize = 16;
pub const DEFAULT_RETRY_MAX_RETRIES: u32 = 4;
pub const DEFAULT_RETRY_BASE_DELAY_MS: u64 = 500;
pub const DEFAULT_RETRY_MAX_DELAY_MS: u64 = 8_000;
pub const DEFAULT_STALL_CAP: usize = 2;
pub const DEFAULT_REPEAT_REMINDER_CAP: usize = 2;
pub const DEFAULT_REPEAT_HARD_CAP: usize = 4;
pub const DEFAULT_TEXT_LOOP_WINDOW: usize = 8;
pub const DEFAULT_TEXT_LOOP_REMINDER_CAP: usize = 1;
pub const DEFAULT_TEXT_LOOP_HARD_CAP: usize = 2;
pub const DEFAULT_MAX_OUTPUT_TOKENS: u64 = 32_000;

/// `[loop_control]` table; absent fields fall back to the defaults above.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LoopControlSection {
    pub max_steps: Option<usize>,
    pub retry_max_retries: Option<u32>,
    pub retry_base_delay_ms: Option<u64>,
    pub retry_max_delay_ms: Option<u64>,
    pub retry_jitter: Option<bool>,
    pub stall_guard: Option<bool>,
    pub stall_cap: Option<usize>,
    pub repeat_breaker: Option<bool>,
    pub repeat_reminder_cap: Option<usize>,
    pub repeat_hard_cap: Option<usize>,
    pub text_loop_breaker: Option<bool>,
    pub text_loop_window: Option<usize>,
    pub text_loop_reminder_cap: Option<usize>,
    pub text_loop_hard_cap: Option<usize>,
    pub max_output_tokens: Option<u64>,
}

/// Resolved loop control after defaults + env overrides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLoopControl {
    pub max_steps: usize,
    pub retry_max_retries: u32,
    pub retry_base_delay_ms: u64,
    pub retry_max_delay_ms: u64,
    pub retry_jitter: bool,
    pub stall_guard: bool,
    pub stall_cap: usize,
    pub repeat_breaker: bool,
    pub repeat_reminder_cap: usize,
    pub repeat_hard_cap: usize,
    pub text_loop_breaker: bool,
    pub text_loop_window: usize,
    pub text_loop_reminder_cap: usize,
    pub text_loop_hard_cap: usize,
    pub max_output_tokens: u64,
}

impl Default for ResolvedLoopControl {
    fn default() -> Self {
        Self {
            max_steps: DEFAULT_MAX_STEPS,
            retry_max_retries: DEFAULT_RETRY_MAX_RETRIES,
            retry_base_delay_ms: DEFAULT_RETRY_BASE_DELAY_MS,
            retry_max_delay_ms: DEFAULT_RETRY_MAX_DELAY_MS,
            retry_jitter: true,
            stall_guard: true,
            stall_cap: DEFAULT_STALL_CAP,
            repeat_breaker: true,
            repeat_reminder_cap: DEFAULT_REPEAT_REMINDER_CAP,
            repeat_hard_cap: DEFAULT_REPEAT_HARD_CAP,
            text_loop_breaker: true,
            text_loop_window: DEFAULT_TEXT_LOOP_WINDOW,
            text_loop_reminder_cap: DEFAULT_TEXT_LOOP_REMINDER_CAP,
            text_loop_hard_cap: DEFAULT_TEXT_LOOP_HARD_CAP,
            max_output_tokens: DEFAULT_MAX_OUTPUT_TOKENS,
        }
    }
}

impl LoopControlSection {
    /// Resolve defaults + table values, then apply non-blank env overrides.
    pub fn resolve(&self) -> ResolvedLoopControl {
        let mut out = ResolvedLoopControl::default();
        if let Some(v) = self.max_steps.filter(|v| *v > 0) {
            out.max_steps = v;
        }
        if let Some(v) = self.retry_max_retries {
            out.retry_max_retries = v;
        }
        if let Some(v) = self.retry_base_delay_ms {
            out.retry_base_delay_ms = v;
        }
        if let Some(v) = self.retry_max_delay_ms {
            out.retry_max_delay_ms = v;
        }
        if let Some(v) = self.retry_jitter {
            out.retry_jitter = v;
        }
        if let Some(v) = self.stall_guard {
            out.stall_guard = v;
        }
        if let Some(v) = self.stall_cap {
            out.stall_cap = v;
        }
        if let Some(v) = self.repeat_breaker {
            out.repeat_breaker = v;
        }
        if let Some(v) = self.repeat_reminder_cap {
            out.repeat_reminder_cap = v;
        }
        if let Some(v) = self.repeat_hard_cap {
            out.repeat_hard_cap = v;
        }
        if let Some(v) = self.text_loop_breaker {
            out.text_loop_breaker = v;
        }
        if let Some(v) = self.text_loop_window.filter(|v| *v > 0) {
            out.text_loop_window = v;
        }
        if let Some(v) = self.text_loop_reminder_cap {
            out.text_loop_reminder_cap = v;
        }
        if let Some(v) = self.text_loop_hard_cap {
            out.text_loop_hard_cap = v;
        }
        if let Some(v) = self.max_output_tokens {
            out.max_output_tokens = v;
        }
        if let Some(v) = env_positive_usize(MAX_STEPS_ENV) {
            out.max_steps = v;
        }
        if let Some(v) = env_u32(RETRY_MAX_RETRIES_ENV) {
            out.retry_max_retries = v;
        }
        if let Some(v) = env_u64(RETRY_BASE_DELAY_MS_ENV) {
            out.retry_base_delay_ms = v;
        }
        if let Some(v) = env_u64(RETRY_MAX_DELAY_MS_ENV) {
            out.retry_max_delay_ms = v;
        }
        if let Some(v) = env_bool(RETRY_JITTER_ENV) {
            out.retry_jitter = v;
        }
        if let Some(v) = env_bool(STALL_GUARD_ENV) {
            out.stall_guard = v;
        }
        if let Some(v) = env_usize(STALL_CAP_ENV) {
            out.stall_cap = v;
        }
        if let Some(v) = env_bool(REPEAT_BREAKER_ENV) {
            out.repeat_breaker = v;
        }
        if let Some(v) = env_usize(REPEAT_REMINDER_CAP_ENV) {
            out.repeat_reminder_cap = v;
        }
        if let Some(v) = env_usize(REPEAT_HARD_CAP_ENV) {
            out.repeat_hard_cap = v;
        }
        if let Some(v) = env_bool(TEXT_LOOP_BREAKER_ENV) {
            out.text_loop_breaker = v;
        }
        if let Some(v) = env_positive_usize(TEXT_LOOP_WINDOW_ENV) {
            out.text_loop_window = v;
        }
        if let Some(v) = env_usize(TEXT_LOOP_REMINDER_CAP_ENV) {
            out.text_loop_reminder_cap = v;
        }
        if let Some(v) = env_usize(TEXT_LOOP_HARD_CAP_ENV) {
            out.text_loop_hard_cap = v;
        }
        if let Some(v) = env_u64(MAX_OUTPUT_TOKENS_ENV) {
            out.max_output_tokens = v;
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
    let raw = env_nonblank(key)?;
    match raw.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn env_u64(key: &str) -> Option<u64> {
    env_nonblank(key)?.parse::<u64>().ok()
}

fn env_u32(key: &str) -> Option<u32> {
    env_nonblank(key)?.parse::<u32>().ok()
}

fn env_usize(key: &str) -> Option<usize> {
    env_nonblank(key)?.parse::<usize>().ok()
}

fn env_positive_usize(key: &str) -> Option<usize> {
    env_usize(key).filter(|v| *v > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_env() -> std::sync::MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn defaults_are_pinned() {
        let _lock = lock_env();
        let r = LoopControlSection::default().resolve();
        assert_eq!(r, ResolvedLoopControl::default());
        assert_eq!(r.max_steps, 16);
        assert_eq!(r.retry_max_retries, 4);
        assert_eq!(r.stall_cap, 2);
        assert_eq!(r.repeat_hard_cap, 4);
        assert_eq!(r.text_loop_window, 8);
        assert_eq!(r.max_output_tokens, 32_000);
    }

    #[test]
    fn section_values_override_defaults() {
        let _lock = lock_env();
        let section = LoopControlSection {
            max_steps: Some(7),
            retry_max_retries: Some(2),
            retry_base_delay_ms: Some(25),
            retry_max_delay_ms: Some(90),
            retry_jitter: Some(false),
            stall_guard: Some(false),
            stall_cap: Some(1),
            repeat_breaker: Some(false),
            repeat_reminder_cap: Some(3),
            repeat_hard_cap: Some(5),
            text_loop_breaker: Some(false),
            text_loop_window: Some(4),
            text_loop_reminder_cap: Some(2),
            text_loop_hard_cap: Some(3),
            max_output_tokens: Some(1_000),
        };
        let r = section.resolve();
        assert_eq!(r.max_steps, 7);
        assert_eq!(r.retry_max_retries, 2);
        assert_eq!(r.retry_base_delay_ms, 25);
        assert_eq!(r.retry_max_delay_ms, 90);
        assert!(!r.retry_jitter);
        assert!(!r.stall_guard);
        assert_eq!(r.stall_cap, 1);
        assert!(!r.repeat_breaker);
        assert_eq!(r.repeat_reminder_cap, 3);
        assert_eq!(r.repeat_hard_cap, 5);
        assert!(!r.text_loop_breaker);
        assert_eq!(r.text_loop_window, 4);
        assert_eq!(r.text_loop_reminder_cap, 2);
        assert_eq!(r.text_loop_hard_cap, 3);
        assert_eq!(r.max_output_tokens, 1_000);
    }

    #[test]
    fn env_overrides_win_and_blank_or_malformed_values_are_ignored() {
        let _lock = lock_env();
        let vars = [
            (MAX_STEPS_ENV, "9"),
            (RETRY_MAX_RETRIES_ENV, "1"),
            (RETRY_BASE_DELAY_MS_ENV, "5"),
            (RETRY_MAX_DELAY_MS_ENV, "50"),
            (RETRY_JITTER_ENV, "0"),
            (STALL_GUARD_ENV, "0"),
            (STALL_CAP_ENV, "3"),
            (REPEAT_BREAKER_ENV, "off"),
            (REPEAT_REMINDER_CAP_ENV, "6"),
            (REPEAT_HARD_CAP_ENV, "8"),
            (TEXT_LOOP_BREAKER_ENV, "false"),
            (TEXT_LOOP_WINDOW_ENV, "5"),
            (TEXT_LOOP_REMINDER_CAP_ENV, "2"),
            (TEXT_LOOP_HARD_CAP_ENV, "4"),
            (MAX_OUTPUT_TOKENS_ENV, "1234"),
        ];
        for (key, value) in vars {
            unsafe { env::set_var(key, value) };
        }
        let r = LoopControlSection::default().resolve();
        assert_eq!(r.max_steps, 9);
        assert_eq!(r.retry_max_retries, 1);
        assert_eq!(r.retry_base_delay_ms, 5);
        assert_eq!(r.retry_max_delay_ms, 50);
        assert!(!r.retry_jitter);
        assert!(!r.stall_guard);
        assert_eq!(r.stall_cap, 3);
        assert!(!r.repeat_breaker);
        assert_eq!(r.repeat_reminder_cap, 6);
        assert_eq!(r.repeat_hard_cap, 8);
        assert!(!r.text_loop_breaker);
        assert_eq!(r.text_loop_window, 5);
        assert_eq!(r.text_loop_reminder_cap, 2);
        assert_eq!(r.text_loop_hard_cap, 4);
        assert_eq!(r.max_output_tokens, 1234);

        // Blank / malformed values are ignored, keeping table/default values.
        for (key, _) in vars {
            unsafe { env::set_var(key, "  ") };
        }
        unsafe { env::set_var(STALL_GUARD_ENV, "maybe") };
        let r = LoopControlSection {
            max_steps: Some(4),
            ..Default::default()
        }
        .resolve();
        assert_eq!(r.max_steps, 4);
        assert!(r.stall_guard);
        assert_eq!(r.repeat_hard_cap, DEFAULT_REPEAT_HARD_CAP);
        for (key, _) in vars {
            unsafe { env::remove_var(key) };
        }
    }

    #[test]
    fn toml_table_parses_and_unknown_fields_are_rejected() {
        let _lock = lock_env();
        let config: crate::Config = crate::parse_toml(
            "[loop_control]\nmax_steps = 6\nstall_cap = 1\nmax_output_tokens = 20000\n",
        )
        .unwrap();
        let r = config.loop_control.resolve();
        assert_eq!(r.max_steps, 6);
        assert_eq!(r.stall_cap, 1);
        assert_eq!(r.max_output_tokens, 20_000);
        assert!(
            crate::parse_toml("[loop_control]\nbogus = 1\n").is_err(),
            "unknown loop_control fields must be rejected"
        );
    }
}
