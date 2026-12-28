//! At-most-once crash matrix, pending-slot policy, watchdog cleanup and
//! terminal dispatch behavior.

mod common;

use common::{Harness, utc};
use omnicode_cron::occurrences::ClaimOutcome;
use omnicode_cron::{NewJob, OccurrenceStatus};

fn recurring_job(
    service: &mut omnicode_cron::CronService,
    schedule: &str,
) -> omnicode_cron::CronJob {
    service
        .add_job(NewJob::new(schedule, "test prompt"))
        .unwrap()
}

#[test]
fn pending_without_claim_restores_once_and_obeys_skip_policy() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let slot = utc(2026, 1, 1, 12, 5, 0);
    let next = utc(2026, 1, 1, 12, 10, 0);

    // Crash state: tick advanced next_run_at and stamped pending_slot, then died
    // before recording a ledger claim.
    let h = Harness::new(base);
    let mut service = h.service();
    let job = recurring_job(&mut service, "*/5 * * * *");
    assert_eq!(job.next_run_at, slot);
    let mut file = h.load(&service);
    file.jobs[0].next_run_at = next;
    file.jobs[0].pending_slot = Some(slot);
    h.save(&service, &file);
    h.at(slot);
    let report = service.tick().unwrap();
    assert_eq!(report.fired.len(), 1);
    assert_eq!(report.fired[0].scheduled_instant, slot);
    assert_eq!(report.fired[0].coalesced_count, 1);
    assert_eq!(h.fires().len(), 1);
    let stored = service.get_job(&job.id).unwrap().unwrap();
    assert_eq!(stored.pending_slot, None);
    assert_eq!(stored.next_run_at, next);
    assert_eq!(stored.last_fired_at, Some(slot));
    let occ = service.ledger().get(&job.id, slot).unwrap().unwrap();
    assert_eq!(occ.status, OccurrenceStatus::Fired);
    // Restored exactly once.
    service.tick().unwrap();
    assert_eq!(h.fires().len(), 1);

    // Same crash state but late beyond grace with catch-up off: policy logs a
    // skip, does not fire, and fast-forwards the schedule.
    let h = Harness::new(base);
    let mut service = h.service_with(|c| c.catch_up_missed = false, "owner-a");
    let job = recurring_job(&mut service, "*/5 * * * *");
    let mut file = h.load(&service);
    file.jobs[0].next_run_at = next;
    file.jobs[0].pending_slot = Some(slot);
    h.save(&service, &file);
    let now = slot + 300_000; // 5 min late > 150 s window
    h.at(now);
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert!(h.fires().is_empty());
    assert_eq!(report.skipped.len(), 1);
    assert!(
        report.skipped[0]
            .reason
            .contains("catch_up_missed disabled")
    );
    let stored = service.get_job(&job.id).unwrap().unwrap();
    assert_eq!(stored.pending_slot, None);
    assert!(stored.next_run_at > now);
    assert!(service.ledger().get(&job.id, slot).unwrap().is_none());
}

#[test]
fn claimed_without_dispatch_is_never_replayed_and_watchdog_clears_pending() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let slot = utc(2026, 1, 1, 12, 5, 0);
    let next = utc(2026, 1, 1, 12, 10, 0);
    let h = Harness::new(base);
    let mut service = h.service_with(|c| c.catch_up_missed = false, "new-owner");
    let job = recurring_job(&mut service, "*/5 * * * *");
    let mut file = h.load(&service);
    file.jobs[0].next_run_at = next;
    file.jobs[0].pending_slot = Some(slot);
    h.save(&service, &file);

    // Simulate a crash after the write-ahead ledger claim (side effects may
    // already have started, so this must never be dispatched again).
    let claimed = service
        .ledger()
        .claim(&job.id, slot, "dead-owner", slot, 600_000)
        .unwrap();
    assert!(matches!(claimed, ClaimOutcome::Claimed(_)));

    h.at(slot + 1_000);
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert!(h.fires().is_empty());
    assert_eq!(report.skipped.len(), 1);
    assert!(report.skipped[0].reason.contains("claim held"));
    assert_eq!(
        service.get_job(&job.id).unwrap().unwrap().pending_slot,
        Some(slot)
    );

    // After the inactivity watchdog elapses the occurrence becomes terminal
    // (timed out), the pending slot is cleared, and no replay happens.
    let later = slot + 600_000;
    h.at(later);
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert_eq!(report.watchdog_expired.len(), 1);
    assert_eq!(
        report.watchdog_expired[0].status,
        OccurrenceStatus::TimedOut
    );
    assert!(
        report
            .skipped
            .iter()
            .any(|s| s.reason.contains("watchdog: inactivity watchdog expired"))
    );
    assert!(h.fires().is_empty());
    let occ = service.ledger().get(&job.id, slot).unwrap().unwrap();
    assert_eq!(occ.status, OccurrenceStatus::TimedOut);
    let stored = service.get_job(&job.id).unwrap().unwrap();
    assert_eq!(stored.pending_slot, None);
    assert_eq!(stored.next_run_at, utc(2026, 1, 1, 12, 20, 0));
}

#[test]
fn terminal_ledger_blocks_double_fire_and_cleans_pending_restore() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let slot = utc(2026, 1, 1, 12, 5, 0);
    let next = utc(2026, 1, 1, 12, 10, 0);
    let h = Harness::new(base);
    let mut service = h.service();
    let job = recurring_job(&mut service, "*/5 * * * *");
    h.at(slot);
    service.tick().unwrap();
    assert_eq!(h.fires().len(), 1);

    // Reset the job to the already-fired slot: the ledger blocks a second fire.
    let mut file = h.load(&service);
    file.jobs[0].next_run_at = slot;
    file.jobs[0].pending_slot = None;
    h.save(&service, &file);
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert_eq!(h.fires().len(), 1);
    assert_eq!(report.skipped.len(), 1);
    assert!(report.skipped[0].reason.contains("already held/terminal"));
    let stored = service.get_job(&job.id).unwrap().unwrap();
    assert_eq!(stored.next_run_at, next);
    assert_eq!(stored.pending_slot, None);

    // Crash after mark_fired but before pending cleanup: terminal occurrence
    // clears pending without re-dispatching.
    let mut file = h.load(&service);
    file.jobs[0].next_run_at = next;
    file.jobs[0].pending_slot = Some(slot);
    h.save(&service, &file);
    h.at(slot + 1_000);
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert_eq!(h.fires().len(), 1);
    assert!(
        report
            .skipped
            .iter()
            .any(|s| s.reason == "occurrence already terminal")
    );
    let stored = service.get_job(&job.id).unwrap().unwrap();
    assert_eq!(stored.pending_slot, None);
    assert_eq!(stored.next_run_at, next);

    // One-shot with a terminal pending occurrence is deleted, never re-fired.
    let h = Harness::new(base);
    let mut service = h.service();
    let due = base + 60_000;
    let one = service
        .add_job(NewJob::new("2026-01-01T12:01:00Z", "one").recurring(false))
        .unwrap();
    let mut file = h.load(&service);
    file.jobs[0].pending_slot = Some(due);
    h.save(&service, &file);
    service
        .ledger()
        .claim(&one.id, due, "owner-a", due, 600_000)
        .unwrap();
    service.ledger().mark_fired(&one.id, due, due).unwrap();
    h.at(due + 1_000);
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert!(h.fires().is_empty());
    assert_eq!(report.deleted, vec![one.id.clone()]);
    assert!(service.get_job(&one.id).unwrap().is_none());
}

#[test]
fn one_shot_claim_crash_is_watchdog_deleted_not_refired() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let due = base + 60_000;
    let h = Harness::new(base);
    let mut service = h.service();
    let one = service
        .add_job(NewJob::new("2026-01-01T12:01:00Z", "one").recurring(false))
        .unwrap();
    let mut file = h.load(&service);
    file.jobs[0].pending_slot = Some(due);
    h.save(&service, &file);
    service
        .ledger()
        .claim(&one.id, due, "dead-owner", due, 600_000)
        .unwrap();
    h.at(due + 600_000);
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert!(h.fires().is_empty());
    assert_eq!(report.watchdog_expired.len(), 1);
    assert_eq!(report.deleted, vec![one.id.clone()]);
    assert!(service.list_jobs().unwrap().is_empty());
    assert_eq!(
        service.ledger().get(&one.id, due).unwrap().unwrap().status,
        OccurrenceStatus::TimedOut
    );
    let deleted = h
        .events()
        .into_iter()
        .find(|e| e.kind == "cron_deleted")
        .expect("deleted event");
    assert_eq!(deleted.payload["reason"], "watchdog expired one-shot");
    service.tick().unwrap();
    assert!(h.fires().is_empty());
}

#[test]
fn dispatch_failure_is_terminal_and_never_retries_the_same_slot() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let slot = utc(2026, 1, 1, 12, 5, 0);
    let next = utc(2026, 1, 1, 12, 10, 0);
    let h = Harness::new(base);
    let mut service = h.service();
    let job = recurring_job(&mut service, "*/5 * * * *");
    h.set_failure(Some("boom"));
    h.at(slot);
    let report = service.tick().unwrap();
    assert_eq!(h.fires().len(), 1);
    assert!(report.fired.is_empty());
    assert_eq!(report.skipped.len(), 1);
    assert!(report.skipped[0].reason.contains("dispatch failed: boom"));
    let occ = service.ledger().get(&job.id, slot).unwrap().unwrap();
    assert_eq!(occ.status, OccurrenceStatus::Failed);
    assert_eq!(occ.error.as_deref(), Some("boom"));
    let stored = service.get_job(&job.id).unwrap().unwrap();
    assert_eq!(stored.next_run_at, next);
    assert_eq!(stored.pending_slot, None);

    // Replaying the failed slot is blocked by the terminal ledger row and the
    // dispatcher is not called again for it.
    h.set_failure(None);
    let mut file = h.load(&service);
    file.jobs[0].next_run_at = slot;
    file.jobs[0].pending_slot = None;
    h.save(&service, &file);
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert_eq!(h.fires().len(), 1);
    assert!(report.skipped[0].reason.contains("already held/terminal"));
    assert_eq!(
        service.ledger().get(&job.id, slot).unwrap().unwrap().status,
        OccurrenceStatus::Failed
    );

    // A later slot still fires normally.
    h.at(next);
    let report = service.tick().unwrap();
    assert_eq!(report.fired.len(), 1);
    assert_eq!(report.fired[0].scheduled_instant, next);
    assert_eq!(h.fires().len(), 2);
    assert_eq!(h.fires()[1].scheduled_instant, next);
    assert_eq!(
        service.ledger().get(&job.id, next).unwrap().unwrap().status,
        OccurrenceStatus::Fired
    );
}

#[test]
fn service_heartbeat_keeps_claimed_occurrence_alive_until_idle() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let slot = utc(2026, 1, 1, 12, 5, 0);
    let h = Harness::new(base);
    let mut service = h.service();
    let job = recurring_job(&mut service, "*/5 * * * *");
    service
        .ledger()
        .claim(&job.id, slot, "worker", slot, 600_000)
        .unwrap();
    h.at(slot + 500_000);
    service.heartbeat(&job.id, slot).unwrap();
    let touched = service.ledger().get(&job.id, slot).unwrap().unwrap();
    assert_eq!(touched.last_activity_at, Some(slot + 500_000));
    assert_eq!(touched.claim_expires_at, Some(slot + 500_000 + 1_860_000));
    // 500 s idle is alive; 600 s idle times out and returns the occurrence.
    h.at(slot + 1_000_000);
    assert!(service.expire_watchdog().unwrap().is_empty());
    h.at(slot + 1_100_000);
    let expired = service.expire_watchdog().unwrap();
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].status, OccurrenceStatus::TimedOut);
    assert_eq!(
        expired[0].error.as_deref(),
        Some("inactivity watchdog expired")
    );
}
