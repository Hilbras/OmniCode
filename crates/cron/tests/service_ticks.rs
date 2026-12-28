//! Tick scheduling policy: ticker slack, catch-up toggle, grace windows,
//! coalescing, one-shot grace and stale final fire.

mod common;

use common::{Harness, utc};
use omnicode_cron::NewJob;

#[test]
fn ticker_slack_within_grace_fires_even_when_catch_up_is_off() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let h = Harness::new(base);
    let mut service = h.service_with(|c| c.catch_up_missed = false, "owner-a");
    let job = service
        .add_job(NewJob::new("* * * * *", "every minute"))
        .unwrap();
    assert_eq!(job.next_run_at, base + 60_000);
    // 1 s late is ticker slack, not a missed occurrence.
    h.at(base + 61_000);
    let report = service.tick().unwrap();
    assert_eq!(report.fired.len(), 1);
    assert_eq!(report.fired[0].coalesced_count, 1);
    assert!(report.skipped.is_empty());
    assert_eq!(h.fires().len(), 1);
}

#[test]
fn missed_beyond_window_skips_when_catch_up_missed_is_false() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let h = Harness::new(base);
    let mut service = h.service_with(|c| c.catch_up_missed = false, "owner-a");
    let job = service
        .add_job(NewJob::new("* * * * *", "minute job"))
        .unwrap();
    let first = base + 60_000;
    assert_eq!(job.next_run_at, first);
    // 125 s late > half-period(minute)=30 s clamped to 120 s window.
    let now = first + 125_000;
    h.at(now);
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert!(h.fires().is_empty());
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].job_id, job.id);
    assert_eq!(report.skipped[0].scheduled_instant, Some(first));
    assert!(
        report.skipped[0]
            .reason
            .contains("catch_up_missed disabled"),
        "reason was {}",
        report.skipped[0].reason
    );
    let stored = service.get_job(&job.id).unwrap().unwrap();
    assert_eq!(stored.pending_slot, None);
    assert!(stored.next_run_at > now);
    assert_eq!(stored.next_run_at, base + 240_000);
    assert!(service.ledger().get(&job.id, first).unwrap().is_none());
}

#[test]
fn catch_up_coalesces_missed_slots_into_one_fire() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let first = base + 60_000; // 12:01

    // Within grace but crossing the next slot: coalesce 2 (12:01, 12:02).
    let h = Harness::new(base);
    let mut service = h.service();
    let job = service
        .add_job(NewJob::new("* * * * *", "minute job"))
        .unwrap();
    h.at(first + 100_000); // 12:02:40
    let report = service.tick().unwrap();
    assert_eq!(report.fired.len(), 1);
    assert_eq!(report.fired[0].scheduled_instant, first);
    assert_eq!(report.fired[0].coalesced_count, 2);
    let fire = &h.fires()[0];
    assert_eq!(fire.coalesced_count, 2);
    assert_eq!(fire.origin.coalesced_count, 2);
    assert_eq!(
        service.get_job(&job.id).unwrap().unwrap().next_run_at,
        base + 180_000
    );

    // Beyond grace with catch-up on: fire once for all missed slots.
    let h = Harness::new(base);
    let mut service = h.service();
    let job = service
        .add_job(NewJob::new("* * * * *", "minute job"))
        .unwrap();
    h.at(first + 160_000); // 12:03:40 -> slots 12:01, 12:02, 12:03
    let report = service.tick().unwrap();
    assert_eq!(report.fired.len(), 1);
    assert_eq!(report.fired[0].coalesced_count, 3);
    assert_eq!(h.fires()[0].origin.coalesced_count, 3);
    assert!(report.skipped.is_empty());
    assert_eq!(
        service.get_job(&job.id).unwrap().unwrap().next_run_at,
        base + 240_000
    );
}

#[test]
fn per_job_grace_minutes_extends_then_limits_catch_up() {
    // 5-minute schedule has a 150 s default window; grace_minutes(5) widens to 300 s.
    let base = utc(2026, 1, 1, 12, 0, 0);
    let slot = utc(2026, 1, 1, 12, 5, 0);

    let h = Harness::new(base);
    let mut service = h.service();
    let job = service
        .add_job(NewJob::new("*/5 * * * *", "five minute").grace_minutes(Some(5)))
        .unwrap();
    assert_eq!(job.next_run_at, slot);
    h.at(slot + 240_000); // 4 min late <= 5 min grace
    let report = service.tick().unwrap();
    assert_eq!(report.fired.len(), 1);
    assert_eq!(report.fired[0].coalesced_count, 1);
    assert_eq!(h.fires().len(), 1);

    // Beyond explicit grace skips even though global catch_up_missed is true.
    let h = Harness::new(base);
    let mut service = h.service();
    let job = service
        .add_job(NewJob::new("*/5 * * * *", "five minute").grace_minutes(Some(5)))
        .unwrap();
    h.at(slot + 360_000); // 6 min late > 5 min grace
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert!(h.fires().is_empty());
    assert_eq!(report.skipped.len(), 1);
    assert!(
        report.skipped[0].reason.contains("grace_minutes"),
        "reason was {}",
        report.skipped[0].reason
    );
    assert!(service.get_job(&job.id).unwrap().unwrap().next_run_at > slot + 360_000);

    // Explicit per-job grace_minutes(0) never catches up past the window.
    let h = Harness::new(base);
    let mut service = h.service();
    service
        .add_job(NewJob::new("* * * * *", "never catch up").grace_minutes(Some(0)))
        .unwrap();
    h.at(base + 61_000 + 120_000); // 121 s late
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert!(report.skipped[0].reason.contains("grace_minutes"));
}

#[test]
fn one_shot_grace_and_explicit_catch_up_opt_in() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let due = base + 60_000;

    // 120 s grace: exactly 120 s late still fires, then the one-shot is deleted.
    let h = Harness::new(base);
    let mut service = h.service();
    let job = service
        .add_job(NewJob::new("2026-01-01T12:01:00Z", "reminder").recurring(false))
        .unwrap();
    assert_eq!(job.next_run_at, due);
    h.at(due + 120_000);
    let report = service.tick().unwrap();
    assert_eq!(report.fired.len(), 1);
    assert_eq!(h.fires().len(), 1);
    assert_eq!(report.deleted, vec![job.id.clone()]);
    assert!(service.list_jobs().unwrap().is_empty());

    // 120 s + 1 ms late: missed one-shot is skipped, logged and deleted.
    let h = Harness::new(base);
    let mut service = h.service();
    let job = service
        .add_job(NewJob::new("2026-01-01T12:01:00Z", "reminder").recurring(false))
        .unwrap();
    h.at(due + 120_001);
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert!(h.fires().is_empty());
    assert_eq!(report.skipped.len(), 1);
    assert!(
        report.skipped[0].reason.contains("beyond catch-up window"),
        "reason was {}",
        report.skipped[0].reason
    );
    assert_eq!(report.deleted, vec![job.id.clone()]);
    assert!(service.get_job(&job.id).unwrap().is_none());

    // Explicit per-job opt-in allows a late one-shot catch-up once.
    let h = Harness::new(base);
    let mut service = h.service();
    let job = service
        .add_job(
            NewJob::new("2026-01-01T12:01:00Z", "late reminder")
                .recurring(false)
                .catch_up_missed(Some(true)),
        )
        .unwrap();
    h.at(due + 300_000);
    let report = service.tick().unwrap();
    assert_eq!(report.fired.len(), 1);
    assert_eq!(h.fires().len(), 1);
    assert_eq!(report.deleted, vec![job.id]);
}

#[test]
fn stale_recurring_fires_final_once_then_deletes() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let h = Harness::new(base);
    let mut service = h.service();
    let job = service
        .add_job(NewJob::new("0 0 * * *", "daily job"))
        .unwrap();
    assert_eq!(job.next_run_at, utc(2026, 1, 2, 0, 0, 0));
    // 8 days after creation: stale (>7d), first slot 2026-01-02 00:00.
    h.at(base + 8 * 86_400_000);
    let report = service.tick().unwrap();
    assert_eq!(report.fired.len(), 1);
    assert!(report.fired[0].stale);
    assert_eq!(report.fired[0].scheduled_instant, utc(2026, 1, 2, 0, 0, 0));
    assert!(report.fired[0].coalesced_count >= 7);
    assert_eq!(report.deleted, vec![job.id.clone()]);
    let fires = h.fires();
    assert_eq!(fires.len(), 1);
    assert!(fires[0].stale);
    assert!(fires[0].origin.stale);
    assert!(fires[0].envelope.contains("stale=\"true\""));
    assert!(service.get_job(&job.id).unwrap().is_none());
    let deleted = h
        .events()
        .into_iter()
        .find(|e| e.kind == "cron_deleted" && e.payload["job_id"] == job.id)
        .expect("stale delete event");
    assert_eq!(deleted.payload["reason"], "stale");
    // No resurrection on the next tick.
    service.tick().unwrap();
    assert_eq!(h.fires().len(), 1);
}

#[test]
fn no_stale_disables_stale_final_fire() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let h = Harness::new(base);
    let mut service = h.service_with(|c| c.no_stale = true, "owner-a");
    let job = service
        .add_job(NewJob::new("0 0 * * *", "daily job"))
        .unwrap();
    h.at(base + 8 * 86_400_000);
    let report = service.tick().unwrap();
    assert_eq!(report.fired.len(), 1);
    assert!(!report.fired[0].stale);
    assert!(report.deleted.is_empty());
    let stored = service.get_job(&job.id).unwrap().unwrap();
    assert!(stored.next_run_at > base + 8 * 86_400_000);
    assert!(!h.fires()[0].stale);
}
