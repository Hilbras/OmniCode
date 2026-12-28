//! OmniCode cron (spec 0020c): schedule parsing (5-field cron, duration,
//! every-phrase, ISO one-shot), jitter/coalescing/stale rules, durable
//! per-session jobs, execution ledger and at-most-once firing service.
//!
//! Leaf crate: no internal crate dependencies (protocol event names are plain
//! strings; SDK/tools wire them at the edge).

pub mod automation;
pub mod automation_crud;
pub mod automation_parse;
pub mod automation_run;
pub mod automation_service;
pub mod automation_shell;
pub mod automation_store;
pub mod expr;
pub mod human;
pub mod jitter;
pub mod leases;
pub mod limits;
pub mod occurrences;
mod phrase;
pub mod schedule;
pub mod service;
mod service_due;
mod service_finalize;
mod service_tick;
pub mod store;

use thiserror::Error;

pub use automation::{
    AuthorContext, Automation, AutomationAction, AutomationCreateRequest, AutomationHost,
    AutomationOutcome, AutomationPromptRequest, AutomationPromptResult, AutomationStatus,
    AutomationTrigger, PromptTarget, run_session_id,
};
pub use automation_service::{
    AutomationConfig, AutomationEvent, AutomationService, AutomationTickReport,
};
pub use automation_store::{AutomationFile, AutomationStore, derive_automation_id};
pub use expr::{CronExpr, next_after_in_tz, parse_cron, resolve_timezone};
pub use human::format_schedule_time;
pub use jitter::{
    apply_jitter, catch_up_window_for, coalesced_slots, fraction_from_id, is_stale, jittered_fire,
};
pub use leases::{LeaderLease, LeaseRecord};
pub use limits::{
    Clock, CronConfig, LEADER_LEASE_TTL_MS, ManualClock, SystemClock, catch_up_window_ms,
    claim_ttl_ms, system_clock,
};
pub use occurrences::{
    ClaimOutcome, Occurrence, OccurrenceLedger, OccurrenceStatus, WatchdogDecision,
    evaluate_watchdog,
};
pub use schedule::{ParsedSchedule, ScheduleInput, parse_duration, parse_schedule};
pub use service::{
    CronEvent, CronFire, CronOrigin, CronService, CronTickReport, FireDispatcher, FireRecord,
    SkipRecord, cron_session_id, render_cron_fire_xml,
};
pub use store::{CronFile, CronJob, CronStore, NewJob, TickLock, derive_job_id};

#[derive(Debug, Error)]
pub enum CronError {
    #[error("Cron scheduling is disabled (OMNICODE_DISABLE_CRON=1).")]
    Disabled,
    #[error("Cron job cap reached (max {0} per session).")]
    CapReached(usize),
    #[error("Prompt exceeds {max} bytes (got {got}).")]
    PromptTooLarge { max: usize, got: usize },
    #[error("Prompt must not be empty.")]
    EmptyPrompt,
    #[error("Invalid cron expression: {0}")]
    InvalidCron(String),
    #[error("Invalid schedule: {0}")]
    InvalidSchedule(String),
    #[error("Invalid timezone: {0}")]
    InvalidTimezone(String),
    #[error("Cron job not found: {0}")]
    NotFound(String),
    #[error("Cron tick refused in headless mode (no gateway work may be started).")]
    HeadlessRefused,
    #[error("Cron tick lock is held by {0}")]
    Locked(String),
    #[error("Automations are disabled.")]
    AutomationsDisabled,
    #[error("Automation not found: {0}")]
    AutomationNotFound(String),
    #[error("Automation belongs to another session/author: {0}")]
    AutomationUnauthorized(String),
    #[error("Automation trigger/action is invalid: {0}")]
    InvalidAutomation(String),
    #[error("Automation action unavailable: {0}")]
    ActionUnavailable(String),
    #[error("Leader lease is held by {0}")]
    LeaseHeld(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("cron json: {0}")]
    Json(#[from] serde_json::Error),
}

pub type CronResult<T> = Result<T, CronError>;
