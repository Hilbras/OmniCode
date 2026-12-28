//! Pinned cron limits, configuration and injectable clock seam (spec 0020c).

use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum active jobs per session.
pub const MAX_JOBS_PER_SESSION: usize = 50;
/// Maximum prompt size (UTF-8 bytes).
pub const MAX_PROMPT_BYTES: usize = 8 * 1024;
/// Recurring jobs older than this fire once with `stale=true` and auto-delete.
pub const STALE_AFTER_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// Minimum catch-up window (half period clamped 120 s .. 2 h).
pub const CATCH_UP_MIN_MS: i64 = 120_000;
/// Maximum catch-up window.
pub const CATCH_UP_MAX_MS: i64 = 2 * 60 * 60 * 1000;
/// One-shot catch-up grace.
pub const ONE_SHOT_GRACE_MS: i64 = 120_000;
/// One-shot jitter cap (forward) for round :00/:30 minutes.
pub const ONE_SHOT_JITTER_MAX_MS: i64 = 90_000;
/// Recurring jitter fraction of the period.
pub const RECURRING_JITTER_FRACTION: f64 = 0.10;
/// Recurring jitter absolute cap.
pub const RECURRING_JITTER_CAP_MS: i64 = 15 * 60 * 1000;
/// Default inactivity watchdog (10 minutes).
pub const DEFAULT_INACTIVITY_TIMEOUT_MS: i64 = 600_000;
/// Script/watchdog hard cap.
pub const SCRIPT_TIMEOUT_MS: i64 = 3_600_000;
/// Claim TTL base (5 minutes).
pub const CLAIM_TTL_BASE_MS: i64 = 300_000;
/// Claim TTL skew added after inactivity × 3.
pub const CLAIM_TTL_SKEW_MS: i64 = 60_000;
/// Claim ledger retention cap (terminal rows per session).
pub const MAX_OCCURRENCES: usize = 2_000;
/// Hard cap on coalesced missed-slot counting per tick.
pub const MAX_COALESCED_SLOTS: usize = 10_000;
/// Tick lock file relative to the OmniCode home.
pub const TICK_LOCK_REL: &str = "cron/.tick.lock";
/// Durable executions ledger filename inside the session directory.
pub const CRON_EXECUTIONS_FILE: &str = "cron-executions.json";
/// Automation store filename under `<home>/cron`.
pub const AUTOMATION_FILE: &str = "automations.json";
/// Automation id prefix.
pub const AUTOMATION_ID_PREFIX: &str = "aut_";
/// Leader lease file relative to the OmniCode home.
pub const LEADER_LEASE_REL: &str = "cron/.leader.lease";
/// Default leader lease TTL.
pub const LEADER_LEASE_TTL_MS: i64 = 60_000;
/// Attempts per automation run before the failure settles.
pub const AUTOMATION_MAX_ATTEMPTS: u32 = 3;
/// Retry delay after a failed automation attempt (same run/session is reused).
pub const AUTOMATION_RETRY_DELAY_MS: i64 = 30_000;
/// Runs later than this after their due slot are marked `late`.
pub const AUTOMATION_LATE_AFTER_MS: i64 = 60_000;
/// Bound for stored automation action output.
pub const AUTOMATION_MAX_OUTPUT_BYTES: usize = 32 * 1024;
/// Default per-home automation parallel job cap.
pub const DEFAULT_MAX_PARALLEL_JOBS: usize = 4;
/// Per-home parallel automation cap env override.
pub const CRON_MAX_PARALLEL_JOBS_ENV: &str = "OMNICODE_CRON_MAX_PARALLEL_JOBS";
/// Default local-system timezone for schedule computation (None = system local).
pub const CRON_TIMEZONE_ENV: &str = "OMNICODE_CRON_TIMEZONE";
pub const DISABLE_CRON_ENV: &str = "OMNICODE_DISABLE_CRON";
pub const CRON_TIMEOUT_ENV: &str = "OMNICODE_CRON_TIMEOUT";
pub const CRON_GRACE_MINUTES_ENV: &str = "OMNICODE_CRON_GRACE_MINUTES";
pub const CRON_CATCH_UP_MISSED_ENV: &str = "OMNICODE_CRON_CATCH_UP_MISSED";
pub const CRON_NO_JITTER_ENV: &str = "OMNICODE_CRON_NO_JITTER";
pub const CRON_NO_STALE_ENV: &str = "OMNICODE_CRON_NO_STALE";

/// Claim TTL = max(inactivity, 300 s) × 3 + 60 s skew; `0` (unlimited watchdog)
/// means claims never expire on their own.
pub fn claim_ttl_ms(inactivity_timeout_ms: i64) -> Option<i64> {
    if inactivity_timeout_ms <= 0 {
        return None;
    }
    Some(
        inactivity_timeout_ms
            .max(CLAIM_TTL_BASE_MS)
            .saturating_mul(3)
            .saturating_add(CLAIM_TTL_SKEW_MS),
    )
}

/// Recurring catch-up window: half the period clamped to 120 s..2 h.
pub fn catch_up_window_ms(period_ms: i64) -> i64 {
    (period_ms.div_euclid(2)).clamp(CATCH_UP_MIN_MS, CATCH_UP_MAX_MS)
}

/// Clock seam for cron timestamps (tests inject a fake clock).
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> i64;
}

#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }
}

pub fn system_clock() -> Arc<dyn Clock> {
    Arc::new(SystemClock)
}

/// Manually controlled clock for deterministic tests/service fake clock.
#[derive(Debug)]
pub struct ManualClock {
    now: Mutex<i64>,
}

impl ManualClock {
    pub fn new(now_ms: i64) -> Self {
        Self {
            now: Mutex::new(now_ms),
        }
    }

    pub fn set(&self, now_ms: i64) {
        if let Ok(mut guard) = self.now.lock() {
            *guard = now_ms;
        }
    }

    pub fn advance(&self, delta_ms: i64) {
        if let Ok(mut guard) = self.now.lock() {
            *guard = guard.saturating_add(delta_ms);
        }
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> i64 {
        self.now.lock().map(|v| *v).unwrap_or(0)
    }
}

/// Cron service configuration (env-resolved via [`CronConfig::from_env`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronConfig {
    pub disabled: bool,
    /// Inactivity watchdog/claim base in ms; `0` = unlimited.
    pub inactivity_timeout_ms: i64,
    /// Hard script/watchdog cap in ms.
    pub script_timeout_ms: i64,
    /// Default catch-up grace override in minutes (`0` = never catch up).
    pub grace_minutes: Option<u32>,
    /// Whether missed fires are caught up/coalesced (false skips with a log).
    pub catch_up_missed: bool,
    /// Disable deterministic jitter (tests / explicit config).
    pub no_jitter: bool,
    /// Disable stale (>7 d) final-fire behavior.
    pub no_stale: bool,
    /// Default schedule timezone pin (`None` = system local timezone).
    pub timezone: Option<String>,
    /// Headless tick refusal (never spawns gateway work).
    pub headless: bool,
}

impl Default for CronConfig {
    fn default() -> Self {
        Self {
            disabled: false,
            inactivity_timeout_ms: DEFAULT_INACTIVITY_TIMEOUT_MS,
            script_timeout_ms: SCRIPT_TIMEOUT_MS,
            grace_minutes: None,
            catch_up_missed: true,
            no_jitter: false,
            no_stale: false,
            timezone: None,
            headless: false,
        }
    }
}

impl CronConfig {
    /// Resolve environment overrides (non-blank, malformed ignored).
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if let Some(v) = env_bool(DISABLE_CRON_ENV) {
            cfg.disabled = v;
        }
        if let Some(secs) = env_i64(CRON_TIMEOUT_ENV).filter(|v| *v >= 0) {
            cfg.inactivity_timeout_ms = secs.saturating_mul(1_000);
        }
        if let Some(mins) =
            env_i64(CRON_GRACE_MINUTES_ENV).filter(|v| *v >= 0 && *v <= u32::MAX as i64)
        {
            cfg.grace_minutes = Some(mins as u32);
        }
        if let Some(v) = env_bool(CRON_CATCH_UP_MISSED_ENV) {
            cfg.catch_up_missed = v;
        }
        if let Some(v) = env_bool(CRON_NO_JITTER_ENV) {
            cfg.no_jitter = v;
        }
        if let Some(v) = env_bool(CRON_NO_STALE_ENV) {
            cfg.no_stale = v;
        }
        if let Some(tz) = std::env::var(CRON_TIMEZONE_ENV)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            cfg.timezone = Some(tz);
        }
        cfg
    }
}

fn env_bool(name: &str) -> Option<bool> {
    let raw = std::env::var(name).ok()?;
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn env_i64(name: &str) -> Option<i64> {
    let raw = std::env::var(name).ok()?;
    raw.trim().parse::<i64>().ok()
}
