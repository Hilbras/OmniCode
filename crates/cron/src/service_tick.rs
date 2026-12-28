//! Tick pass: watchdog expiry, pending-slot recovery, due-job selection and
//! at-most-once dispatch (policy in `service_due.rs`, finalization in
//! `service_finalize.rs`).

use crate::CronResult;
use crate::jitter::{is_stale, jittered_fire};
use crate::occurrences::ClaimOutcome;
use crate::service::{CronFire, CronService, CronTickReport, SkipRecord};
use crate::service_due::{DueDecision, decide_due};
use crate::service_finalize::{emit_deleted, finish_fire, remove_job_save, skip_job};
use crate::store::CronFile;
use serde_json::json;

pub(crate) fn tick(service: &mut CronService) -> CronResult<CronTickReport> {
    if service.config.headless {
        return Err(crate::CronError::HeadlessRefused);
    }
    let now = service.clock.now_ms();
    let _lock = service.acquire_tick_lock(now)?;
    let mut report = CronTickReport::default();
    if service.config.disabled {
        return Ok(report);
    }
    let mut file = service.store.load()?;
    expire_orphans(service, &mut file, &mut report, now)?;
    recover_pending(service, &mut file, &mut report, now)?;
    let ids: Vec<String> = file
        .jobs
        .iter()
        .filter(|j| j.pending_slot.is_none() && j.next_run_at <= now)
        .map(|j| j.id.clone())
        .collect();
    for id in ids {
        process_due(service, &mut file, &mut report, &id, now)?;
    }
    Ok(report)
}

fn expire_orphans(
    service: &CronService,
    file: &mut CronFile,
    report: &mut CronTickReport,
    now: i64,
) -> CronResult<()> {
    let expired = service.ledger.expire_inactive(
        now,
        service.config.inactivity_timeout_ms,
        service.config.script_timeout_ms,
    )?;
    if expired.is_empty() {
        return Ok(());
    }
    let mut changed = false;
    for occ in expired {
        let job_id = occ.job_id.clone();
        let mut deleted = false;
        if let Some(idx) = file.jobs.iter().position(|j| j.id == job_id) {
            if !file.jobs[idx].recurring {
                file.jobs.remove(idx);
                report.deleted.push(job_id.clone());
                deleted = true;
                changed = true;
            } else if file.jobs[idx].pending_slot == Some(occ.scheduled_instant) {
                file.jobs[idx].pending_slot = None;
                changed = true;
            }
        }
        if deleted {
            emit_deleted(service, &job_id, "watchdog expired one-shot");
        }
        report.skipped.push(SkipRecord {
            job_id: job_id.clone(),
            scheduled_instant: Some(occ.scheduled_instant),
            reason: format!(
                "watchdog: {}",
                occ.error.as_deref().unwrap_or("occurrence timed out")
            ),
        });
        report.watchdog_expired.push(occ);
    }
    if changed {
        service.save_file(file)?;
    }
    Ok(())
}

fn recover_pending(
    service: &CronService,
    file: &mut CronFile,
    report: &mut CronTickReport,
    now: i64,
) -> CronResult<()> {
    let pending: Vec<(String, i64)> = file
        .jobs
        .iter()
        .filter_map(|j| j.pending_slot.map(|slot| (j.id.clone(), slot)))
        .collect();
    for (job_id, slot) in pending {
        let Some(idx) = file.jobs.iter().position(|j| j.id == job_id) else {
            continue;
        };
        let job = file.jobs[idx].clone();
        match service.ledger.get(&job_id, slot)? {
            Some(existing) if existing.status.is_terminal() => {
                let stale = job.recurring && is_stale(job.created_at, now, service.config.no_stale);
                if stale {
                    remove_job_save(service, file, report, &job.id, "stale")?;
                } else if !job.recurring {
                    remove_job_save(service, file, report, &job.id, "fired one-shot")?;
                } else {
                    if let Some(current) = file.jobs.iter_mut().find(|j| j.id == job.id) {
                        current.pending_slot = None;
                    }
                    service.save_file(file)?;
                }
                report.skipped.push(SkipRecord {
                    job_id: job.id,
                    scheduled_instant: Some(slot),
                    reason: "occurrence already terminal".into(),
                });
                continue;
            }
            Some(_) => {
                // Claimed before a crash: never replay (side effects may exist).
                report.skipped.push(SkipRecord {
                    job_id: job.id,
                    scheduled_instant: Some(slot),
                    reason: "occurrence claim held; awaiting watchdog or owner".into(),
                });
                continue;
            }
            None => {}
        }
        let parsed = match job.parsed_schedule() {
            Ok(parsed) => parsed,
            Err(err) => {
                let reason = format!("invalid schedule: {err}");
                skip_job(service, file, report, &job, None, slot, now, reason)?;
                continue;
            }
        };
        match decide_due(&job, &parsed, now, &service.config, slot) {
            DueDecision::Skip { reason } => {
                skip_job(
                    service,
                    file,
                    report,
                    &job,
                    Some(&parsed),
                    slot,
                    now,
                    reason,
                )?;
            }
            DueDecision::Fire {
                stale,
                coalesced_count,
            } => {
                match service.ledger.claim(
                    &job.id,
                    slot,
                    &service.owner,
                    now,
                    service.config.inactivity_timeout_ms,
                )? {
                    ClaimOutcome::Held(_) => {
                        report.skipped.push(SkipRecord {
                            job_id: job.id,
                            scheduled_instant: Some(slot),
                            reason: "occurrence claim held by another owner".into(),
                        });
                        continue;
                    }
                    ClaimOutcome::AlreadyTerminal(_) => {
                        if let Some(current) = file.jobs.iter_mut().find(|j| j.id == job.id) {
                            current.pending_slot = None;
                        }
                        service.save_file(file)?;
                        report.skipped.push(SkipRecord {
                            job_id: job.id,
                            scheduled_instant: Some(slot),
                            reason: "occurrence already terminal".into(),
                        });
                        continue;
                    }
                    ClaimOutcome::Claimed(_) => {}
                }
                let next_run = if job.recurring && job.next_run_at <= now {
                    jittered_fire(
                        &job.id,
                        &parsed,
                        now,
                        job.created_at,
                        true,
                        service.config.no_jitter,
                    )
                } else {
                    None
                };
                let fire =
                    CronFire::build(&job, &service.session_id, slot, now, coalesced_count, stale);
                let result = dispatch_and_mark(service, report, &fire);
                finish_fire(
                    service,
                    file,
                    report,
                    &job,
                    slot,
                    now,
                    stale,
                    coalesced_count,
                    next_run,
                    result,
                )?;
            }
        }
    }
    Ok(())
}

fn process_due(
    service: &CronService,
    file: &mut CronFile,
    report: &mut CronTickReport,
    job_id: &str,
    now: i64,
) -> CronResult<()> {
    let Some(idx) = file.jobs.iter().position(|j| j.id == job_id) else {
        return Ok(());
    };
    let job = file.jobs[idx].clone();
    if job.pending_slot.is_some() || job.next_run_at > now {
        return Ok(());
    }
    let slot = job.next_run_at;
    let parsed = match job.parsed_schedule() {
        Ok(parsed) => parsed,
        Err(err) => {
            let reason = format!("invalid schedule: {err}");
            return skip_job(service, file, report, &job, None, slot, now, reason);
        }
    };
    let (stale, coalesced_count) = match decide_due(&job, &parsed, now, &service.config, slot) {
        DueDecision::Skip { reason } => {
            return skip_job(
                service,
                file,
                report,
                &job,
                Some(&parsed),
                slot,
                now,
                reason,
            );
        }
        DueDecision::Fire {
            stale,
            coalesced_count,
        } => (stale, coalesced_count),
    };
    let next_next = jittered_fire(
        &job.id,
        &parsed,
        now,
        job.created_at,
        job.recurring,
        service.config.no_jitter,
    );
    // At-most-once ordering: advance next_run_at AND stamp pending_slot in ONE
    // save BEFORE claiming/dispatching.
    if let Some(current) = file.jobs.get_mut(idx) {
        if let Some(next) = next_next {
            current.next_run_at = next;
        }
        current.pending_slot = Some(slot);
    }
    service.save_file(file)?;
    match service.ledger.claim(
        &job.id,
        slot,
        &service.owner,
        now,
        service.config.inactivity_timeout_ms,
    )? {
        ClaimOutcome::Held(_) | ClaimOutcome::AlreadyTerminal(_) => {
            if let Some(current) = file.jobs.iter_mut().find(|j| j.id == job.id) {
                current.pending_slot = None;
            }
            service.save_file(file)?;
            report.skipped.push(SkipRecord {
                job_id: job.id,
                scheduled_instant: Some(slot),
                reason: "occurrence claim already held/terminal".into(),
            });
            return Ok(());
        }
        ClaimOutcome::Claimed(_) => {}
    }
    let fire = CronFire::build(&job, &service.session_id, slot, now, coalesced_count, stale);
    let result = dispatch_and_mark(service, report, &fire);
    finish_fire(
        service,
        file,
        report,
        &job,
        slot,
        now,
        stale,
        coalesced_count,
        next_next,
        result,
    )
}

fn dispatch_and_mark(
    service: &CronService,
    report: &mut CronTickReport,
    fire: &CronFire,
) -> Result<(), String> {
    let result = (service.dispatcher)(fire.clone());
    let now = service.clock.now_ms();
    match &result {
        Ok(()) => {
            service
                .ledger
                .mark_fired(&fire.job_id, fire.scheduled_instant, now)
                .map_err(|e| e.to_string())?;
            service.emit(
                "cron_fired",
                json!({
                    "origin": fire.origin,
                    "prompt": fire.prompt,
                    "job_id": fire.job_id,
                    "scheduled_instant": fire.scheduled_instant,
                    "envelope": fire.envelope,
                }),
            );
        }
        Err(err) => {
            service
                .ledger
                .mark_failed(&fire.job_id, fire.scheduled_instant, now, err)
                .map_err(|e| e.to_string())?;
            report.skipped.push(SkipRecord {
                job_id: fire.job_id.clone(),
                scheduled_instant: Some(fire.scheduled_instant),
                reason: format!("dispatch failed: {err}"),
            });
        }
    }
    result
}
