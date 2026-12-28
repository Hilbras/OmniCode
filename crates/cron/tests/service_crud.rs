//! Cron service CRUD, events, envelope, own-session injection and controls.

mod common;

use common::{Harness, utc};
use omnicode_cron::{
    CronError, NewJob, OccurrenceStatus, TickLock, cron_session_id, render_cron_fire_xml,
};

#[test]
fn service_crud_events_envelope_and_own_session() {
    let base = utc(2026, 1, 1, 12, 1, 0);
    let first_fire = utc(2026, 1, 1, 12, 5, 0);
    let next_fire = utc(2026, 1, 1, 12, 10, 0);
    let h = Harness::new(base);
    let mut service = h.service();

    let job = service
        .add_job(NewJob::new("*/5 * * * *", "check status"))
        .unwrap();
    assert_eq!(job.id.len(), 8);
    assert!(job.id.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(job.schedule, "*/5 * * * *");
    assert_eq!(job.timezone.as_deref(), Some("UTC"));
    assert_eq!(job.prompt, "check status");
    assert_eq!(job.created_at, base);
    assert!(job.recurring);
    assert_eq!(job.next_run_at, first_fire);
    assert_eq!(job.pending_slot, None);
    assert_eq!(job.last_fired_at, None);
    assert_eq!(job.next_fire_at(), first_fire);
    assert_eq!(job.human_schedule(), "every 5 minutes");
    assert_eq!(service.next_fire_at().unwrap(), Some(first_fire));
    assert_eq!(service.next_fire_for(&job.id).unwrap(), Some(first_fire));
    assert_eq!(service.next_fire_for("missing").unwrap(), None);
    assert_eq!(service.get_job(&job.id).unwrap().unwrap(), job);
    assert_eq!(service.list_jobs().unwrap(), vec![job.clone()]);

    let events = h.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, "cron_created");
    assert_eq!(events[0].payload["job_id"], job.id);
    assert_eq!(events[0].payload["schedule"], "*/5 * * * *");
    assert_eq!(events[0].payload["recurring"], true);
    assert_eq!(events[0].payload["next_fire_at"], first_fire);
    assert_eq!(events[0].payload["job"]["id"], job.id);

    // Not due before next_run_at: tick is a no-op.
    h.at(first_fire - 1);
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert!(h.fires().is_empty());

    // Due at exact slot: fires once in its own cron session.
    h.at(first_fire);
    let report = service.tick().unwrap();
    assert_eq!(report.fired.len(), 1);
    let rec = &report.fired[0];
    assert_eq!(rec.job_id, job.id);
    assert_eq!(rec.scheduled_instant, first_fire);
    assert_eq!(rec.coalesced_count, 1);
    assert!(!rec.stale);
    assert!(rec.recurring);
    assert!(report.skipped.is_empty());
    assert!(report.deleted.is_empty());

    let fires = h.fires();
    assert_eq!(fires.len(), 1);
    let fire = &fires[0];
    assert_eq!(fire.job_id, job.id);
    assert_eq!(fire.owner_session_id, "sess-owner");
    assert_eq!(fire.session_id, format!("cron-{}", job.id));
    assert_eq!(fire.session_id, cron_session_id(&job.id));
    assert_ne!(fire.session_id, fire.owner_session_id);
    assert!(fire.skip_memory);
    assert_eq!(fire.scheduled_instant, first_fire);
    assert_eq!(fire.fired_at, first_fire);
    assert_eq!(fire.schedule, "*/5 * * * *");
    assert_eq!(fire.prompt, "check status");
    assert_eq!(fire.coalesced_count, 1);
    assert!(!fire.stale);
    assert!(fire.recurring);
    assert_eq!(fire.origin.kind, "cron");
    assert_eq!(fire.origin.job_id, job.id);
    assert_eq!(fire.origin.cron, "*/5 * * * *");
    assert!(fire.origin.recurring);
    assert_eq!(fire.origin.coalesced_count, 1);
    assert!(!fire.origin.stale);
    assert_eq!(
        fire.envelope,
        format!(
            "<cron-fire jobId=\"{}\" cron=\"*/5 * * * *\" recurring=\"true\" coalescedCount=\"1\" stale=\"false\">\n<prompt>\ncheck status\n</prompt>\n</cron-fire>",
            job.id
        )
    );
    let origin_json = serde_json::to_value(&fire.origin).unwrap();
    for key in [
        "kind",
        "jobId",
        "cron",
        "recurring",
        "coalescedCount",
        "stale",
    ] {
        assert!(origin_json.get(key).is_some(), "missing origin key {key}");
    }
    assert_eq!(origin_json["jobId"], job.id);

    let fired_event = h
        .events()
        .into_iter()
        .find(|e| e.kind == "cron_fired")
        .expect("cron_fired event");
    assert_eq!(fired_event.payload["job_id"], job.id);
    assert_eq!(fired_event.payload["prompt"], "check status");
    assert_eq!(fired_event.payload["scheduled_instant"], first_fire);
    assert_eq!(fired_event.payload["origin"]["jobId"], job.id);
    assert_eq!(fired_event.payload["origin"]["coalescedCount"], 1);

    // Durable job and ledger both advanced.
    let stored = service.get_job(&job.id).unwrap().unwrap();
    assert_eq!(stored.next_run_at, next_fire);
    assert_eq!(stored.pending_slot, None);
    assert_eq!(stored.last_fired_at, Some(first_fire));
    let occ = service.ledger().get(&job.id, first_fire).unwrap().unwrap();
    assert_eq!(occ.status, OccurrenceStatus::Fired);
    assert_eq!(occ.fired_at, Some(first_fire));

    // Same-time tick never double fires.
    let report = service.tick().unwrap();
    assert!(report.fired.is_empty());
    assert_eq!(h.fires().len(), 1);

    // Delete emits cron_deleted; deleting missing is typed NotFound.
    assert!(matches!(
        service.delete_job("missing"),
        Err(CronError::NotFound(id)) if id == "missing"
    ));
    let removed = service.delete_job(&job.id).unwrap();
    assert_eq!(removed.id, job.id);
    assert!(service.list_jobs().unwrap().is_empty());
    let deleted_event = h
        .events()
        .into_iter()
        .rfind(|e| e.kind == "cron_deleted")
        .expect("cron_deleted event");
    assert_eq!(deleted_event.payload["job_id"], job.id);
    assert_eq!(deleted_event.payload["reason"], "deleted");
}

#[test]
fn envelope_escapes_attribute_values() {
    let xml = render_cron_fire_xml("a\"b&c", "0 0 * * *", true, 2, false, "line1\nline2");
    assert_eq!(
        xml,
        "<cron-fire jobId=\"a&quot;b&amp;c\" cron=\"0 0 * * *\" recurring=\"true\" coalescedCount=\"2\" stale=\"false\">\n<prompt>\nline1\nline2\n</prompt>\n</cron-fire>"
    );
}

#[test]
fn service_schedule_forms_timezone_pin_and_one_shot_deletion() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let h = Harness::new(base);
    let mut service = h.service();

    // Duration anchored at creation + interval.
    let dur = service
        .add_job(NewJob::new("30m", "duration prompt"))
        .unwrap();
    assert_eq!(dur.next_run_at, base + 1_800_000);
    assert_eq!(dur.human_schedule(), "every 30 minutes");
    h.at(base + 1_800_000);
    let report = service.tick().unwrap();
    assert_eq!(report.fired.len(), 1);
    let stored = service.get_job(&dur.id).unwrap().unwrap();
    assert_eq!(stored.next_run_at, base + 3_600_000);

    // Every-phrase is normalized to cron semantics with human copy.
    let mon = service
        .add_job(NewJob::new("every monday 9am", "monday prompt"))
        .unwrap();
    assert_eq!(mon.next_run_at, utc(2026, 1, 5, 9, 0, 0));
    assert_eq!(mon.human_schedule(), "every Monday at 09:00");

    // IANA pin owns compute (09:00 New York in January is 14:00 UTC).
    let tz = service
        .add_job(NewJob::new("0 9 * * *", "tz prompt").timezone(Some("America/New_York".into())))
        .unwrap();
    assert_eq!(tz.timezone.as_deref(), Some("America/New_York"));
    // 09:00 New York on Jan 1 is 14:00 UTC, after the 12:00 UTC creation time.
    assert_eq!(tz.next_run_at, utc(2026, 1, 1, 14, 0, 0));
    assert_eq!(tz.human_schedule(), "at 09:00 every day");

    // Naive ISO one-shot uses the pinned timezone; absolute ISO is exact.
    let naive = service
        .add_job(
            NewJob::new("2026-01-02T09:00:00", "naive one shot")
                .timezone(Some("America/New_York".into()))
                .recurring(false),
        )
        .unwrap();
    assert_eq!(naive.next_run_at, utc(2026, 1, 2, 14, 0, 0));
    assert_eq!(naive.human_schedule(), "once at 2026-01-02T09:00:00-05:00");
    let iso = service
        .add_job(
            NewJob::new("2026-01-02T03:04:05Z", "iso one shot")
                .timezone(None)
                .recurring(false),
        )
        .unwrap();
    assert_eq!(iso.next_run_at, utc(2026, 1, 2, 3, 4, 5));

    // First pin fire: Jan 1 14:00 UTC (09:00 EST) -> next daily Jan 2 14:00 UTC.
    let tz_first = utc(2026, 1, 1, 14, 0, 0);
    h.at(tz_first);
    let report = service.tick().unwrap();
    assert!(report.fired.iter().any(|r| r.job_id == tz.id));
    assert!(service.get_job(&naive.id).unwrap().is_some());
    assert_eq!(
        service.get_job(&tz.id).unwrap().unwrap().next_run_at,
        utc(2026, 1, 2, 14, 0, 0)
    );

    // Absolute ISO fires at its instant and is deleted with a durable event.
    let iso_time = utc(2026, 1, 2, 3, 4, 5);
    h.at(iso_time);
    let report = service.tick().unwrap();
    assert!(report.fired.iter().any(|r| r.job_id == iso.id));
    assert_eq!(report.deleted, vec![iso.id.clone()]);
    let delete_event = h
        .events()
        .into_iter()
        .filter(|e| e.kind == "cron_deleted")
        .find(|e| e.payload["job_id"] == iso.id)
        .expect("one-shot deleted event");
    assert_eq!(delete_event.payload["reason"], "fired one-shot");
    assert!(service.get_job(&iso.id).unwrap().is_none());

    // Timezone cron and naive one-shot both fire at Jan 2 14:00 UTC / 09:00 EST.
    let tz_fire = utc(2026, 1, 2, 14, 0, 0);
    h.at(tz_fire);
    let report = service.tick().unwrap();
    let fired_ids: Vec<&str> = report.fired.iter().map(|r| r.job_id.as_str()).collect();
    assert!(fired_ids.contains(&tz.id.as_str()));
    assert!(fired_ids.contains(&naive.id.as_str()));
    assert!(report.deleted.contains(&naive.id));
    let delete_event = h
        .events()
        .into_iter()
        .filter(|e| e.kind == "cron_deleted")
        .find(|e| e.payload["job_id"] == naive.id)
        .expect("naive one-shot deleted event");
    assert_eq!(delete_event.payload["reason"], "fired one-shot");
    assert!(service.get_job(&naive.id).unwrap().is_none());
    let naive_fires = h.fires().iter().filter(|f| f.job_id == naive.id).count();
    assert_eq!(naive_fires, 1);
    service.tick().unwrap();
    assert_eq!(h.fires().iter().filter(|f| f.job_id == naive.id).count(), 1);
}

#[test]
fn service_controls_disabled_headless_and_tick_lock() {
    // Disabled: creation refused, tick is a quiet empty pass.
    let h = Harness::new(utc(2026, 1, 1, 12, 0, 0));
    let mut disabled = h.service_with(|c| c.disabled = true, "owner-a");
    assert!(matches!(
        disabled.add_job(NewJob::new("*/5 * * * *", "no")),
        Err(CronError::Disabled)
    ));
    let report = disabled.tick().unwrap();
    assert!(report.fired.is_empty() && report.skipped.is_empty() && report.deleted.is_empty());
    assert!(!h.home.join("cron/.tick.lock").exists());

    // Headless refuses to tick before touching the lock or jobs.
    let mut headless = h.service_with(|c| c.headless = true, "owner-a");
    assert!(matches!(headless.tick(), Err(CronError::HeadlessRefused)));
    assert!(!h.home.join("cron/.tick.lock").exists());

    // A held per-home lock blocks ticks with the holder name.
    let mut normal = h.service();
    let guard = TickLock::acquire(&h.home, "other-ticker", 1).unwrap();
    assert!(matches!(
        normal.tick(),
        Err(CronError::Locked(holder)) if holder == "other-ticker"
    ));
    drop(guard);
    assert!(normal.tick().is_ok());
    assert!(!h.home.join("cron/.tick.lock").exists());
}
