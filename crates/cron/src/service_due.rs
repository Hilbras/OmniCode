//! Pure due-job policy: late/grace classification, catch-up toggle, stale final
//! fire and coalesced slot counting (shared by fresh ticks and pending restore).

use crate::jitter::{catch_up_window_for, coalesced_slots, is_stale};
use crate::limits::{CronConfig, MAX_COALESCED_SLOTS};
use crate::schedule::ParsedSchedule;
use crate::store::CronJob;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DueDecision {
    Fire { stale: bool, coalesced_count: usize },
    Skip { reason: String },
}

pub(crate) fn decide_due(
    job: &CronJob,
    parsed: &ParsedSchedule,
    now_ms: i64,
    config: &CronConfig,
    slot_ms: i64,
) -> DueDecision {
    let late_by = now_ms.saturating_sub(slot_ms).max(0);
    let stale = job.recurring && is_stale(job.created_at, now_ms, config.no_stale);
    if !stale {
        let window = catch_up_window_for(
            parsed,
            job.recurring,
            job.grace_minutes.or(config.grace_minutes),
            job.created_at,
            slot_ms,
        );
        if late_by > window {
            let can_catch_up = match job.catch_up_missed {
                Some(flag) => flag,
                // One-shots only catch up late when explicitly opted in.
                None if job.recurring => job.grace_minutes.is_none() && config.catch_up_missed,
                None => false,
            };
            if !can_catch_up {
                let catch_up_off = job.catch_up_missed == Some(false)
                    || (job.catch_up_missed.is_none()
                        && job.recurring
                        && job.grace_minutes.is_none()
                        && !config.catch_up_missed);
                let reason = if catch_up_off {
                    format!(
                        "catch_up_missed disabled; missed fire skipped (late {late_by}ms > {window}ms)"
                    )
                } else if job.recurring && job.grace_minutes.is_some() {
                    format!(
                        "missed fire beyond grace_minutes window (late {late_by}ms > {window}ms); skipped"
                    )
                } else {
                    format!(
                        "missed fire beyond catch-up window (late {late_by}ms > {window}ms); skipped"
                    )
                };
                return DueDecision::Skip { reason };
            }
        }
    }
    let coalesced_count = if job.recurring && late_by > 0 {
        coalesced_slots(
            &job.id,
            parsed,
            job.created_at,
            slot_ms,
            now_ms,
            true,
            config.no_jitter,
            MAX_COALESCED_SLOTS,
        )
        .0
    } else {
        1
    };
    DueDecision::Fire {
        stale,
        coalesced_count,
    }
}
