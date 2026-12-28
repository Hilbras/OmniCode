//! Durable cron store round-trip, limits, tick lock and env config tests.

mod common;

use common::{Harness, utc};
use omnicode_cron::limits::{
    MAX_JOBS_PER_SESSION, MAX_PROMPT_BYTES, catch_up_window_ms, claim_ttl_ms,
};
use omnicode_cron::{
    CronConfig, CronError, CronFile, CronJob, CronStore, NewJob, TickLock, derive_job_id,
};

fn sample_job(id: &str, next_run_at: i64) -> CronJob {
    CronJob {
        id: id.to_string(),
        schedule: "*/5 * * * *".to_string(),
        timezone: Some("UTC".to_string()),
        prompt: format!("prompt {id}"),
        created_at: utc(2026, 1, 1, 12, 0, 0),
        recurring: true,
        next_run_at,
        pending_slot: None,
        grace_minutes: None,
        catch_up_missed: None,
        last_fired_at: None,
    }
}

#[test]
fn store_round_trip_is_atomic_tolerant_and_sorted() {
    let dir = tempfile::tempdir().unwrap();
    let store = CronStore::new(dir.path(), "s1");
    assert!(store.path().ends_with("sessions/s1/cron.json"));

    let missing = store.load().unwrap();
    assert_eq!(missing, CronFile::default());
    assert_eq!(missing.version, 1);
    assert_eq!(missing.next_seq, 0);

    let mut file = CronFile {
        version: 1,
        next_seq: 2,
        jobs: vec![sample_job("bbbbbbbb", 200), sample_job("aaaaaaaa", 100)],
    };
    store.save(&file).unwrap();
    assert!(!store.path().with_extension("json.tmp").exists());
    let loaded = store.load().unwrap();
    assert_eq!(loaded, file);
    let sorted_jobs = loaded.sorted_jobs();
    let sorted: Vec<&str> = sorted_jobs.iter().map(|j| j.id.as_str()).collect();
    assert_eq!(sorted, vec!["aaaaaaaa", "bbbbbbbb"]);

    // Unknown top-level and job fields are ignored (forward compatible).
    let raw = std::fs::read_to_string(store.path()).unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&raw).unwrap();
    value["future_top"] = serde_json::json!(true);
    value["jobs"][0]["future_job"] = serde_json::json!({"x": 1});
    std::fs::write(store.path(), serde_json::to_vec(&value).unwrap()).unwrap();
    let tolerant = store.load().unwrap();
    assert_eq!(tolerant.jobs.len(), 2);
    assert_eq!(tolerant.jobs[0].id, "bbbbbbbb");

    // Invalid JSON is a typed error, never a panic.
    std::fs::write(store.path(), b"{not json").unwrap();
    assert!(matches!(store.load(), Err(CronError::Json(_))));

    // upsert replaces by id; remove returns the removed job.
    file.jobs.push(sample_job("cccccccc", 300));
    let before = file.jobs.len();
    store
        .upsert(&mut file, sample_job("bbbbbbbb", 400))
        .unwrap();
    assert_eq!(file.jobs.len(), before);
    let reloaded = store.load().unwrap();
    assert_eq!(
        reloaded
            .jobs
            .iter()
            .find(|j| j.id == "bbbbbbbb")
            .unwrap()
            .next_run_at,
        400
    );
    let removed = store.remove(&mut file, "cccccccc").unwrap().unwrap();
    assert_eq!(removed.id, "cccccccc");
    assert!(store.remove(&mut file, "missing").unwrap().is_none());
}

#[test]
fn job_ids_are_deterministic_eight_hex() {
    let id = derive_job_id("sess-1", 1, 0);
    assert_eq!(id.len(), 8);
    assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(id, derive_job_id("sess-1", 1, 0));
    assert_ne!(id, derive_job_id("sess-1", 2, 0));
    assert_ne!(id, derive_job_id("sess-2", 1, 0));
    assert_ne!(id, derive_job_id("sess-1", 1, 1));
}

#[test]
fn limits_and_config_defaults_are_pinned() {
    assert_eq!(MAX_JOBS_PER_SESSION, 50);
    assert_eq!(MAX_PROMPT_BYTES, 8192);
    assert_eq!(claim_ttl_ms(0), None);
    assert_eq!(claim_ttl_ms(-5), None);
    assert_eq!(claim_ttl_ms(600_000), Some(1_860_000));
    assert_eq!(claim_ttl_ms(100_000), Some(960_000));
    assert_eq!(claim_ttl_ms(3_600_000), Some(10_860_000));
    assert_eq!(catch_up_window_ms(60_000), 120_000);
    assert_eq!(catch_up_window_ms(3_600_000), 1_800_000);
    assert_eq!(catch_up_window_ms(24 * 3_600_000), 7_200_000);

    let cfg = CronConfig::default();
    assert!(!cfg.disabled);
    assert_eq!(cfg.inactivity_timeout_ms, 600_000);
    assert_eq!(cfg.script_timeout_ms, 3_600_000);
    assert_eq!(cfg.grace_minutes, None);
    assert!(cfg.catch_up_missed);
    assert!(!cfg.no_jitter);
    assert!(!cfg.no_stale);
    assert_eq!(cfg.timezone, None);
    assert!(!cfg.headless);
}

#[test]
fn env_config_overrides_and_invalid_values_are_ignored() {
    const KEYS: [&str; 7] = [
        "OMNICODE_DISABLE_CRON",
        "OMNICODE_CRON_TIMEOUT",
        "OMNICODE_CRON_GRACE_MINUTES",
        "OMNICODE_CRON_CATCH_UP_MISSED",
        "OMNICODE_CRON_NO_JITTER",
        "OMNICODE_CRON_NO_STALE",
        "OMNICODE_CRON_TIMEZONE",
    ];

    let clear = || {
        for key in KEYS {
            // SAFETY: this test is the only env mutator in this test binary.
            unsafe { std::env::remove_var(key) };
        }
    };
    clear();
    assert_eq!(CronConfig::from_env(), CronConfig::default());

    // SAFETY: this test is the only env mutator in this test binary.
    unsafe {
        std::env::set_var("OMNICODE_DISABLE_CRON", "1");
        std::env::set_var("OMNICODE_CRON_TIMEOUT", "0");
        std::env::set_var("OMNICODE_CRON_GRACE_MINUTES", "0");
        std::env::set_var("OMNICODE_CRON_CATCH_UP_MISSED", "false");
        std::env::set_var("OMNICODE_CRON_NO_JITTER", "yes");
        std::env::set_var("OMNICODE_CRON_NO_STALE", "on");
        std::env::set_var("OMNICODE_CRON_TIMEZONE", "UTC");
    }
    let cfg = CronConfig::from_env();
    assert!(cfg.disabled);
    assert_eq!(cfg.inactivity_timeout_ms, 0);
    assert_eq!(cfg.grace_minutes, Some(0));
    assert!(!cfg.catch_up_missed);
    assert!(cfg.no_jitter);
    assert!(cfg.no_stale);
    assert_eq!(cfg.timezone.as_deref(), Some("UTC"));

    // Malformed values fall back to defaults instead of failing config load.
    // SAFETY: this test is the only env mutator in this test binary.
    unsafe {
        std::env::set_var("OMNICODE_DISABLE_CRON", "maybe");
        std::env::set_var("OMNICODE_CRON_TIMEOUT", "-5");
        std::env::set_var("OMNICODE_CRON_GRACE_MINUTES", "abc");
        std::env::set_var("OMNICODE_CRON_CATCH_UP_MISSED", "nope");
        std::env::set_var("OMNICODE_CRON_NO_JITTER", "2");
        std::env::set_var("OMNICODE_CRON_NO_STALE", "");
        std::env::set_var("OMNICODE_CRON_TIMEZONE", "   ");
    }
    assert_eq!(CronConfig::from_env(), CronConfig::default());
    clear();
}

#[test]
fn tick_lock_is_exclusive_released_and_reclaims_dead_pid() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let lock = TickLock::acquire(home, "ticker-a", 123).unwrap();
    let lock_path = home.join("cron/.tick.lock");
    assert!(lock_path.exists());
    assert!(matches!(
        TickLock::acquire(home, "ticker-b", 124),
        Err(CronError::Locked(holder)) if holder == "ticker-a"
    ));
    drop(lock);
    assert!(!lock_path.exists());
    let again = TickLock::acquire(home, "ticker-b", 125).unwrap();
    drop(again);

    // A lock left by a crashed process (dead PID) is reclaimed.
    std::fs::create_dir_all(home.join("cron")).unwrap();
    std::fs::write(&lock_path, "crashed\n4294967294\n100\n").unwrap();
    let reclaimed = TickLock::acquire(home, "fresh", 200).unwrap();
    assert!(lock_path.exists());
    drop(reclaimed);
    assert!(!lock_path.exists());
}

#[test]
fn service_enforces_validation_caps_and_not_found() {
    let h = Harness::new(utc(2026, 1, 1, 12, 0, 0));
    let mut service = h.service();

    assert!(matches!(
        service.add_job(NewJob::new("*/5 * * * *", "   ")),
        Err(CronError::EmptyPrompt)
    ));
    let huge = "x".repeat(MAX_PROMPT_BYTES + 1);
    assert!(matches!(
        service.add_job(NewJob::new("*/5 * * * *", huge)),
        Err(CronError::PromptTooLarge {
            max: 8192,
            got: 8193
        })
    ));
    assert!(matches!(
        service.add_job(NewJob::new("not a schedule", "hi")),
        Err(CronError::InvalidCron(_)) | Err(CronError::InvalidSchedule(_))
    ));
    assert!(matches!(
        service.add_job(NewJob::new("*/5 * * * *", "hi").timezone(Some("Not/AZone".into()))),
        Err(CronError::InvalidTimezone(_))
    ));
    assert!(matches!(
        service.add_job(NewJob::new("2020-01-01T00:00:00Z", "past").recurring(false)),
        Err(CronError::InvalidSchedule(_))
    ));
    assert!(matches!(
        service.delete_job("missing"),
        Err(CronError::NotFound(id)) if id == "missing"
    ));

    // 50 jobs cap per session.
    for i in 0..MAX_JOBS_PER_SESSION {
        let job = service
            .add_job(NewJob::new("0 0 1 1 *", format!("job {i}")))
            .unwrap();
        assert_eq!(job.id.len(), 8);
    }
    assert_eq!(service.list_jobs().unwrap().len(), 50);
    assert!(matches!(
        service.add_job(NewJob::new("0 0 1 1 *", "one too many")),
        Err(CronError::CapReached(50))
    ));
    // Disabled service refuses creation but still lists/deletes persisted jobs.
    let mut disabled = h.service_with(|c| c.disabled = true, "owner-a");
    assert!(matches!(
        disabled.add_job(NewJob::new("*/5 * * * *", "no")),
        Err(CronError::Disabled)
    ));
    assert_eq!(disabled.list_jobs().unwrap().len(), 50);
}
