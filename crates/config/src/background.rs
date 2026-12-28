//! `[background]` configuration: background task limits, Bash timeout/auto-bg
//! and print-mode background handling (spec 0020a).

use std::env;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const BACKGROUND_MAX_RUNNING_ENV: &str = "OMNICODE_BACKGROUND_MAX_RUNNING_TASKS";
pub const BACKGROUND_BASH_TIMEOUT_ENV: &str = "OMNICODE_BACKGROUND_BASH_TASK_TIMEOUT_S";
pub const BACKGROUND_PRINT_MODE_ENV: &str = "OMNICODE_BACKGROUND_PRINT_BACKGROUND_MODE";
pub const BACKGROUND_PRINT_WAIT_ENV: &str = "OMNICODE_BACKGROUND_PRINT_WAIT_CEILING_S";
pub const BACKGROUND_PRINT_MAX_TURNS_ENV: &str = "OMNICODE_BACKGROUND_PRINT_MAX_TURNS";
pub const BACKGROUND_KEEP_ALIVE_ENV: &str = "OMNICODE_BACKGROUND_KEEP_ALIVE_ON_EXIT";

pub const DEFAULT_BASH_TASK_TIMEOUT_S: u64 = 600;
pub const DEFAULT_PRINT_WAIT_CEILING_S: u64 = 2_147_483;
pub const DEFAULT_PRINT_MAX_TURNS: u64 = 100_000;

/// What print mode does when the main turn ends with pending background tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrintBackgroundMode {
    Exit,
    Drain,
    #[default]
    Steer,
}

impl PrintBackgroundMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "exit" => Some(Self::Exit),
            "drain" => Some(Self::Drain),
            "steer" => Some(Self::Steer),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exit => "exit",
            Self::Drain => "drain",
            Self::Steer => "steer",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BackgroundSection {
    /// Maximum concurrently running background tasks (unset = no cap).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_running_tasks: Option<usize>,
    /// Keep running background tasks when the session closes (default false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_alive_on_exit: Option<bool>,
    /// Move a foreground Bash command to the background on timeout (default true).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bash_auto_background_on_timeout: Option<bool>,
    /// Default background Bash timeout in seconds (`0` = none; default 600; print default 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bash_task_timeout_s: Option<u64>,
    /// Print mode pending-task behavior: `exit` | `drain` | `steer` (default steer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print_background_mode: Option<String>,
    /// Wall-clock ceiling for print-mode drain/steer waits in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print_wait_ceiling_s: Option<u64>,
    /// Max new turns triggered by background completions in print steer mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print_max_turns: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBackgroundConfig {
    pub max_running_tasks: Option<usize>,
    pub keep_alive_on_exit: bool,
    pub bash_auto_background_on_timeout: bool,
    pub bash_task_timeout_ms: Option<u64>,
    pub print_background_mode: PrintBackgroundMode,
    pub print_wait_ceiling_ms: u64,
    pub print_max_turns: u64,
}

impl Default for ResolvedBackgroundConfig {
    fn default() -> Self {
        Self {
            max_running_tasks: None,
            keep_alive_on_exit: false,
            bash_auto_background_on_timeout: true,
            bash_task_timeout_ms: Some(DEFAULT_BASH_TASK_TIMEOUT_S * 1000),
            print_background_mode: PrintBackgroundMode::Steer,
            print_wait_ceiling_ms: DEFAULT_PRINT_WAIT_CEILING_S * 1000,
            print_max_turns: DEFAULT_PRINT_MAX_TURNS,
        }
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

fn env_u64(key: &str) -> Option<u64> {
    env_nonblank(key)?.parse::<u64>().ok()
}

impl BackgroundSection {
    /// Resolve defaults + env overrides; `print_mode` switches the default
    /// background Bash timeout to none (`0`) when unset.
    pub fn resolve(&self, print_mode: bool) -> ResolvedBackgroundConfig {
        let mut out = ResolvedBackgroundConfig::default();
        if let Some(v) = self.max_running_tasks {
            out.max_running_tasks = (v > 0).then_some(v);
        }
        if let Some(v) = env_u64(BACKGROUND_MAX_RUNNING_ENV)
            && v > 0
        {
            out.max_running_tasks = Some(v as usize);
        }
        out.keep_alive_on_exit = self.keep_alive_on_exit.unwrap_or(false);
        if let Some(v) = env_bool(BACKGROUND_KEEP_ALIVE_ENV) {
            out.keep_alive_on_exit = v;
        }
        out.bash_auto_background_on_timeout = self.bash_auto_background_on_timeout.unwrap_or(true);
        let mut timeout_s = self.bash_task_timeout_s;
        if let Some(v) = env_u64(BACKGROUND_BASH_TIMEOUT_ENV) {
            timeout_s = Some(v);
        }
        let effective = match timeout_s {
            Some(0) => None,
            Some(s) => Some(s.saturating_mul(1000)),
            None if print_mode => None,
            None => Some(DEFAULT_BASH_TASK_TIMEOUT_S * 1000),
        };
        out.bash_task_timeout_ms = effective;
        let mode = self
            .print_background_mode
            .as_deref()
            .and_then(PrintBackgroundMode::parse)
            .unwrap_or_default();
        out.print_background_mode = env_nonblank(BACKGROUND_PRINT_MODE_ENV)
            .as_deref()
            .and_then(PrintBackgroundMode::parse)
            .unwrap_or(mode);
        out.print_wait_ceiling_ms = self
            .print_wait_ceiling_s
            .filter(|v| *v > 0)
            .unwrap_or(DEFAULT_PRINT_WAIT_CEILING_S)
            .saturating_mul(1000);
        if let Some(v) = env_u64(BACKGROUND_PRINT_WAIT_ENV)
            && v > 0
        {
            out.print_wait_ceiling_ms = v.saturating_mul(1000);
        }
        out.print_max_turns = self
            .print_max_turns
            .filter(|v| *v > 0)
            .unwrap_or(DEFAULT_PRINT_MAX_TURNS);
        if let Some(v) = env_u64(BACKGROUND_PRINT_MAX_TURNS_ENV)
            && v > 0
        {
            out.print_max_turns = v;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_resolution() {
        let r = BackgroundSection::default().resolve(false);
        assert_eq!(r.max_running_tasks, None);
        assert!(!r.keep_alive_on_exit);
        assert!(r.bash_auto_background_on_timeout);
        assert_eq!(r.bash_task_timeout_ms, Some(600_000));
        assert_eq!(r.print_background_mode, PrintBackgroundMode::Steer);
        assert_eq!(r.print_wait_ceiling_ms, 2_147_483_000);
        assert_eq!(r.print_max_turns, 100_000);
        let print = BackgroundSection::default().resolve(true);
        assert_eq!(print.bash_task_timeout_ms, None);

        let custom: BackgroundSection = toml::from_str(
            "max_running_tasks = 4\nkeep_alive_on_exit = true\nbash_auto_background_on_timeout = false\nbash_task_timeout_s = 0\nprint_background_mode = \"drain\"\nprint_wait_ceiling_s = 5\nprint_max_turns = 2\n",
        )
        .unwrap();
        if env::var(BACKGROUND_MAX_RUNNING_ENV).is_err()
            && env::var(BACKGROUND_BASH_TIMEOUT_ENV).is_err()
        {
            let r = custom.resolve(false);
            assert_eq!(r.max_running_tasks, Some(4));
            assert!(r.keep_alive_on_exit);
            assert!(!r.bash_auto_background_on_timeout);
            assert_eq!(r.bash_task_timeout_ms, None);
            assert_eq!(r.print_background_mode, PrintBackgroundMode::Drain);
            assert_eq!(r.print_wait_ceiling_ms, 5_000);
            assert_eq!(r.print_max_turns, 2);
        }
        assert!(toml::from_str::<BackgroundSection>("bogus = 1").is_err());
        assert_eq!(
            PrintBackgroundMode::parse("EXIT"),
            Some(PrintBackgroundMode::Exit)
        );
        assert_eq!(PrintBackgroundMode::parse("nope"), None);
    }
}
