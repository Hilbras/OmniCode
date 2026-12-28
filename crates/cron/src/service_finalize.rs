//! Tick finalization helpers: skip/deleted bookkeeping, durable saves and
//! fire-completion bookkeeping shared by fresh ticks and pending recovery.

use crate::CronResult;
use crate::jitter::jittered_fire;
use crate::schedule::ParsedSchedule;
use crate::service::{CronService, CronTickReport, FireRecord, SkipRecord};
use crate::store::{CronFile, CronJob};
use serde_json::json;

const DAY_MS: i64 = 86_400_000;

pub(crate) fn emit_deleted(service: &CronService, job_id: &str, reason: &str) {
    service.emit("cron_deleted", json!({"job_id": job_id, "reason": reason}));
}

pub(crate) fn remove_job_save(
    service: &CronService,
    file: &mut CronFile,
    report: &mut CronTickReport,
    job_id: &str,
    reason: &str,
) -> CronResult<()> {
    let removed = file
        .jobs
        .iter()
        .position(|j| j.id == job_id)
        .map(|pos| file.jobs.remove(pos))
        .is_some();
    if removed {
        report.deleted.push(job_id.to_string());
        emit_deleted(service, job_id, reason);
    }
    service.save_file(file)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn skip_job(
    service: &CronService,
    file: &mut CronFile,
    report: &mut CronTickReport,
    job: &CronJob,
    parsed: Option<&ParsedSchedule>,
    slot: i64,
    now: i64,
    reason: String,
) -> CronResult<()> {
    tracing::warn!(job_id = %job.id, "{reason}");
    report.skipped.push(SkipRecord {
        job_id: job.id.clone(),
        scheduled_instant: Some(slot),
        reason,
    });
    if !job.recurring {
        return remove_job_save(service, file, report, &job.id, "missed one-shot expired");
    }
    if let Some(current) = file.jobs.iter_mut().find(|j| j.id == job.id) {
        if current.next_run_at <= now {
            current.next_run_at = parsed
                .and_then(|p| {
                    jittered_fire(
                        &job.id,
                        p,
                        now,
                        job.created_at,
                        true,
                        service.config.no_jitter,
                    )
                })
                .unwrap_or_else(|| now.saturating_add(DAY_MS));
        }
        current.pending_slot = None;
    }
    service.save_file(file)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn finish_fire(
    service: &CronService,
    file: &mut CronFile,
    report: &mut CronTickReport,
    job: &CronJob,
    slot: i64,
    now: i64,
    stale: bool,
    coalesced_count: usize,
    next_run: Option<i64>,
    dispatch_result: Result<(), String>,
) -> CronResult<()> {
    let delete_after = !job.recurring || stale;
    if delete_after {
        let reason = if stale { "stale" } else { "fired one-shot" };
        remove_job_save(service, file, report, &job.id, reason)?;
    } else {
        if let Some(current) = file.jobs.iter_mut().find(|j| j.id == job.id) {
            current.pending_slot = None;
            current.last_fired_at = Some(now);
            if let Some(next) = next_run {
                current.next_run_at = next;
            }
        }
        service.save_file(file)?;
    }
    if dispatch_result.is_ok() {
        report.fired.push(FireRecord {
            job_id: job.id.clone(),
            scheduled_instant: slot,
            coalesced_count,
            stale,
            recurring: job.recurring,
        });
    }
    Ok(())
}
