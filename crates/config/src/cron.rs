//! `[cron]` configuration: schedule defaults, watchdog timeout, catch-up
//! policy and default timezone (spec 0020c/d). Env overrides win; invalid
//! values are ignored.

use std::env;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const CRON_DISABLED_ENV: &str = "OMNICODE_DISABLE_CRON";
pub const CRON_TIMEOUT_ENV: &str = "OMNICODE_CRON_TIMEOUT";
pub const CRON_GRACE_MINUTES_ENV: &str = "OMNICODE_CRON_GRACE_MINUTES";
pub const CRON_CATCH_UP_MISSED_ENV: &str = "OMNICODE_CRON_CATCH_UP_MISSED";
pub const CRON_NO_JITTER_ENV: &str = "OMNICODE_CRON_NO_JITTER";
pub const CRON_NO_STALE_ENV: &str = "OMNICODE_CRON_NO_STALE";
pub const CRON_TIMEZONE_ENV: &str = "OMNICODE_CRON_TIMEZONE";

pub const DEFAULT_CRON_INACTIVITY_TIMEOUT_S: u64 = 600;
pub const CRON_SCRIPT_TIMEOUT_MS: i64 = 3_600_000;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CronSection {
    /// Disable scheduling globally (`OMNICODE_DISABLE_CRON=1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    /// Inactivity watchdog in seconds (`0` = unlimited; default 600).
    #[serde(default, alias = "timeout", skip_serializing_if = "Option::is_none")]
    pub timeout_s: Option<u64>,
    /// Default catch-up grace override in minutes (`0` = never).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grace_minutes: Option<u32>,
    /// Catch up missed fires (default true; false skips with a logged reason).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catch_up_missed: Option<bool>,
    /// Disable deterministic jitter (tests / explicit config).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_jitter: Option<bool>,
    /// Disable stale (>7 days) final fire behavior.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_stale: Option<bool>,
    /// Default IANA timezone pin for schedules (None = system local zone).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCronConfig {
    pub disabled: bool,
    pub inactivity_timeout_ms: i64,
    pub script_timeout_ms: i64,
    pub grace_minutes: Option<u32>,
    pub catch_up_missed: bool,
    pub no_jitter: bool,
    pub no_stale: bool,
    pub timezone: Option<String>,
}

impl Default for ResolvedCronConfig {
    fn default() -> Self {
        Self {
            disabled: false,
            inactivity_timeout_ms: (DEFAULT_CRON_INACTIVITY_TIMEOUT_S * 1000) as i64,
            script_timeout_ms: CRON_SCRIPT_TIMEOUT_MS,
            grace_minutes: None,
            catch_up_missed: true,
            no_jitter: false,
            no_stale: false,
            timezone: None,
        }
    }
}

impl CronSection {
    /// Incremental layer merge: fields set in `other` replace this section's.
    pub fn merge_from(&mut self, other: &CronSection) {
        if other.disabled.is_some() {
            self.disabled = other.disabled;
        }
        if other.timeout_s.is_some() {
            self.timeout_s = other.timeout_s;
        }
        if other.grace_minutes.is_some() {
            self.grace_minutes = other.grace_minutes;
        }
        if other.catch_up_missed.is_some() {
            self.catch_up_missed = other.catch_up_missed;
        }
        if other.no_jitter.is_some() {
            self.no_jitter = other.no_jitter;
        }
        if other.no_stale.is_some() {
            self.no_stale = other.no_stale;
        }
        if other.timezone.is_some() {
            self.timezone = other.timezone.clone();
        }
    }
}

impl CronSection {
    /// Resolve config fields + env overrides (`OMNICODE_*` wins; malformed
    /// env values are ignored so config loading never fails on env noise).
    pub fn resolve(&self) -> ResolvedCronConfig {
        let default = ResolvedCronConfig::default();
        let timeout_s = env_u64(CRON_TIMEOUT_ENV).or(self.timeout_s);
        let inactivity_timeout_ms = match timeout_s {
            Some(secs) => (secs as i64).saturating_mul(1000),
            None => default.inactivity_timeout_ms,
        };
        let grace_minutes = env_u64(CRON_GRACE_MINUTES_ENV)
            .filter(|v| *v <= u32::MAX as u64)
            .map(|v| v as u32)
            .or(self.grace_minutes);
        ResolvedCronConfig {
            disabled: env_bool(CRON_DISABLED_ENV)
                .or(self.disabled)
                .unwrap_or(false),
            inactivity_timeout_ms,
            script_timeout_ms: CRON_SCRIPT_TIMEOUT_MS,
            grace_minutes,
            catch_up_missed: env_bool(CRON_CATCH_UP_MISSED_ENV)
                .or(self.catch_up_missed)
                .unwrap_or(true),
            no_jitter: env_bool(CRON_NO_JITTER_ENV)
                .or(self.no_jitter)
                .unwrap_or(false),
            no_stale: env_bool(CRON_NO_STALE_ENV)
                .or(self.no_stale)
                .unwrap_or(false),
            timezone: env_nonblank(CRON_TIMEZONE_ENV)
                .or_else(|| self.timezone.clone().filter(|v| !v.trim().is_empty())),
        }
    }
}

pub(crate) fn env_nonblank(key: &str) -> Option<String> {
    let raw = env::var(key).ok()?;
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub(crate) fn env_bool(key: &str) -> Option<bool> {
    let raw = env::var(key).ok()?;
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

pub(crate) fn env_u64(key: &str) -> Option<u64> {
    env_nonblank(key)?.parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_unknown_fields() {
        let resolved = CronSection::default().resolve();
        assert!(!resolved.disabled);
        assert_eq!(resolved.inactivity_timeout_ms, 600_000);
        assert_eq!(resolved.script_timeout_ms, 3_600_000);
        assert_eq!(resolved.grace_minutes, None);
        assert!(resolved.catch_up_missed);
        assert!(!resolved.no_jitter);
        assert!(!resolved.no_stale);
        assert_eq!(resolved.timezone, None);
        assert!(toml::from_str::<CronSection>("bogus = 1\n").is_err());
        let parsed: CronSection = toml::from_str(
            "timeout_s = 0\ngrace_minutes = 5\nno_jitter = true\nno_stale = true\ntimezone = \"UTC\"\n",
        )
        .unwrap();
        assert_eq!(parsed.timeout_s, Some(0));
        assert_eq!(parsed.grace_minutes, Some(5));
        assert_eq!(parsed.timezone.as_deref(), Some("UTC"));
        let alias: CronSection = toml::from_str("timeout = 30\n").unwrap();
        assert_eq!(alias.timeout_s, Some(30));
    }
}
