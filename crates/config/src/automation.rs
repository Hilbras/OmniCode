//! `[automation]` configuration: enable switch, current timezone default and
//! per-home parallel run limit (spec 0020d).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cron::{CRON_TIMEZONE_ENV, env_bool, env_nonblank, env_u64};

pub const AUTOMATIONS_ENABLED_ENV: &str = "OMNICODE_AUTOMATIONS_ENABLED";
pub const CRON_MAX_PARALLEL_JOBS_ENV: &str = "OMNICODE_CRON_MAX_PARALLEL_JOBS";
pub const DEFAULT_MAX_PARALLEL_JOBS: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AutomationSection {
    /// Enable automation entities and triggers (default true).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Default timezone for automation triggers without a `tz`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    /// Maximum automation runs dispatched per home tick (default 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_parallel_jobs: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAutomationConfig {
    pub enabled: bool,
    pub timezone: Option<String>,
    pub max_parallel_jobs: usize,
}

impl Default for ResolvedAutomationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            timezone: None,
            max_parallel_jobs: DEFAULT_MAX_PARALLEL_JOBS,
        }
    }
}

impl AutomationSection {
    /// Incremental layer merge: fields set in `other` replace this section's.
    pub fn merge_from(&mut self, other: &AutomationSection) {
        if other.enabled.is_some() {
            self.enabled = other.enabled;
        }
        if other.timezone.is_some() {
            self.timezone = other.timezone.clone();
        }
        if other.max_parallel_jobs.is_some() {
            self.max_parallel_jobs = other.max_parallel_jobs;
        }
    }
}

impl AutomationSection {
    /// Resolve defaults + env overrides. `OMNICODE_CRON_MAX_PARALLEL_JOBS` is
    /// parsed strictly when set; malformed values fall back to config/default.
    pub fn resolve(&self) -> ResolvedAutomationConfig {
        let enabled = env_bool(AUTOMATIONS_ENABLED_ENV)
            .or(self.enabled)
            .unwrap_or(true);
        let timezone = env_nonblank(CRON_TIMEZONE_ENV)
            .or_else(|| self.timezone.clone().filter(|v| !v.trim().is_empty()));
        let max_parallel_jobs = env_u64(CRON_MAX_PARALLEL_JOBS_ENV)
            .filter(|v| *v > 0)
            .map(|v| v as usize)
            .or(self.max_parallel_jobs.filter(|v| *v > 0))
            .unwrap_or(DEFAULT_MAX_PARALLEL_JOBS);
        ResolvedAutomationConfig {
            enabled,
            timezone,
            max_parallel_jobs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_merge_and_unknown_fields() {
        let resolved = AutomationSection::default().resolve();
        assert!(resolved.enabled);
        assert_eq!(resolved.max_parallel_jobs, DEFAULT_MAX_PARALLEL_JOBS);
        let custom: AutomationSection = toml::from_str(
            "enabled = false\ntimezone = \"America/New_York\"\nmax_parallel_jobs = 2\n",
        )
        .unwrap();
        assert_eq!(custom.enabled, Some(false));
        assert_eq!(custom.timezone.as_deref(), Some("America/New_York"));
        assert_eq!(custom.max_parallel_jobs, Some(2));
        assert!(toml::from_str::<AutomationSection>("bogus = true\n").is_err());
    }
}
