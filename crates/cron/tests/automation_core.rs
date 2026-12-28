//! Automation core tests: triggers/validation, store, leader lease, CRUD.
mod automation_common;
mod common;

use std::sync::Arc;

use automation_common::*;
use common::{Harness, utc};
use omnicode_cron::automation::resolve_at;
use omnicode_cron::{
    AuthorContext, AutomationAction, AutomationConfig, AutomationService, AutomationStatus,
    AutomationStore, AutomationTrigger, CronError, LeaderLease, PromptTarget, run_session_id,
};
use serde_json::{Value, json};

#[test]
fn trigger_math_and_validation_matrix() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    assert_eq!(
        resolve_at("in 10 minutes", base, Some("UTC"), None).unwrap(),
        base + 600_000
    );
    assert_eq!(
        resolve_at("2026-01-02T09:00:00Z", base, None, None).unwrap(),
        utc(2026, 1, 2, 9, 0, 0)
    );
    assert_eq!(
        resolve_at("2026-01-02T09:00:00", base, Some("America/New_York"), None).unwrap(),
        utc(2026, 1, 2, 14, 0, 0)
    );
    assert!(resolve_at("not a date", base, None, None).is_err());
    assert!(resolve_at("in nope", base, None, None).is_err());

    assert_eq!(
        omnicode_cron::automation::trigger_first_due(&at_trigger("in 10 minutes"), base, None)
            .unwrap(),
        Some(base + 600_000)
    );
    let every = AutomationTrigger::Every {
        every: "1 hour".into(),
        tz: None,
    };
    assert_eq!(
        omnicode_cron::automation::trigger_first_due(&every, base, None).unwrap(),
        Some(base + 3_600_000)
    );
    // Missed every slots are skipped, keeping phase.
    assert_eq!(
        omnicode_cron::automation::trigger_next_due(
            &every,
            base + 3_600_000,
            base + 2 * 3_600_000 + 10,
            None
        )
        .unwrap(),
        Some(base + 3 * 3_600_000)
    );
    let cron = AutomationTrigger::Cron {
        cron: "0 9 * * *".into(),
        tz: Some("America/New_York".into()),
    };
    assert_eq!(
        omnicode_cron::automation::trigger_first_due(&cron, base, None).unwrap(),
        Some(utc(2026, 1, 1, 14, 0, 0))
    );
    assert!(matches!(
        omnicode_cron::automation::trigger_first_due(
            &AutomationTrigger::Cron {
                cron: "0 0 31 2 *".into(),
                tz: Some("UTC".into()),
            },
            base,
            None
        ),
        Err(CronError::InvalidAutomation(_))
    ));
    let event = AutomationTrigger::Event {
        server: "ci".into(),
        event: "build.changed".into(),
        args: Some(json!({"build": 7})),
    };
    assert_eq!(
        omnicode_cron::automation::trigger_first_due(&event, base, None).unwrap(),
        None
    );
    assert!(event.matches_event("ci", "build.changed", Some(&json!({"build": 7, "x": 1}))));
    assert!(!event.matches_event("ci", "build.changed", Some(&json!({"build": 8}))));
    assert!(!event.matches_event("other", "build.changed", Some(&json!({"build": 7}))));
    assert!(!event.matches_event("ci", "build.changed", None));

    // Prompt target validation.
    let bad = request(
        "bad",
        at_trigger("in 1 minute"),
        AutomationAction::Prompt {
            prompt: "hi".into(),
            to: Some(PromptTarget {
                session: Some("s-1".into()),
                subagent: Some("coder".into()),
                model: None,
            }),
        },
    );
    let h = Harness::new(base);
    let (svc, _) = service(&h, "host-a", Arc::new(FakeHost::default()));
    assert!(matches!(
        svc.create(bad),
        Err(CronError::InvalidAutomation(_))
    ));
    let bad_model = request(
        "bad model",
        at_trigger("in 1 minute"),
        AutomationAction::Prompt {
            prompt: "hi".into(),
            to: Some(PromptTarget {
                session: None,
                subagent: Some("coder".into()),
                model: Some("broken".into()),
            }),
        },
    );
    assert!(matches!(
        svc.create(bad_model),
        Err(CronError::InvalidAutomation(_))
    ));
    let code = request(
        "code",
        at_trigger("in 1 minute"),
        AutomationAction::Code {
            code: "return 1".into(),
            args: None,
        },
    );
    assert!(matches!(
        svc.create(code),
        Err(CronError::ActionUnavailable(_))
    ));
    assert_eq!(run_session_id("aut_abcd1234", 1), "ses_aut_abcd1234_1");
    assert_eq!(run_session_id("aut_abcd1234", 2), "ses_aut_abcd1234_2");
}

#[test]
fn store_round_trip_is_atomic_and_tolerant() {
    let h = Harness::new(utc(2026, 1, 1, 12, 0, 0));
    let store = AutomationStore::new(&h.home);
    assert!(store.path().ends_with("cron/automations.json"));
    assert!(store.list().unwrap().is_empty());
    let (svc, _) = service(&h, "host-a", Arc::new(FakeHost::default()));
    let created = svc
        .create(request(
            "morning",
            at_trigger("in 10 minutes"),
            prompt_action("hello"),
        ))
        .unwrap();
    assert!(created.id.starts_with("aut_"));
    assert_eq!(created.id.len(), 12);
    let loaded = store.get(&created.id).unwrap().unwrap();
    assert_eq!(loaded, created);
    assert!(!store.path().with_extension("json.tmp").exists());

    // Unknown fields are ignored; invalid JSON is a typed error.
    let raw = std::fs::read_to_string(store.path()).unwrap();
    let mut value: Value = serde_json::from_str(&raw).unwrap();
    value["future_top"] = json!(true);
    value["automations"][0]["future"] = json!({"ok": true});
    std::fs::write(store.path(), serde_json::to_vec(&value).unwrap()).unwrap();
    assert_eq!(store.list().unwrap().len(), 1);
    std::fs::write(store.path(), b"{bad").unwrap();
    assert!(matches!(store.list(), Err(CronError::Json(_))));
}

#[test]
fn leader_lease_is_exclusive_renewable_and_expires() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let lease = LeaderLease::acquire(home, "host-a", 1_000, 60_000).unwrap();
    let record = LeaderLease::read(home).unwrap().unwrap();
    assert_eq!(record.owner, "host-a");
    assert_eq!(record.expires_at, 61_000);
    assert!(matches!(
        LeaderLease::acquire(home, "host-b", 2_000, 60_000),
        Err(CronError::LeaseHeld(owner)) if owner == "host-a"
    ));
    // Same owner renews.
    let renewed = LeaderLease::acquire(home, "host-a", 30_000, 60_000).unwrap();
    assert_eq!(renewed.expires_at(), 90_000);
    assert_eq!(
        LeaderLease::read(home).unwrap().unwrap().acquired_at,
        record.acquired_at
    );
    // Expired lease can be taken over.
    let taken = LeaderLease::acquire(home, "host-b", 90_000, 60_000).unwrap();
    assert_eq!(taken.owner(), "host-b");
    drop(lease);
    // The old holder dropping after takeover must not delete the new lease.
    assert_eq!(LeaderLease::read(home).unwrap().unwrap().owner, "host-b");
    drop(renewed);
    assert_eq!(LeaderLease::read(home).unwrap().unwrap().owner, "host-b");
    drop(taken);
    assert!(LeaderLease::read(home).unwrap().is_none());
    // ^ read returns None for missing file; release removed it.
}

#[test]
fn service_crud_events_and_author_matching() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let h = Harness::new(base);
    let host = Arc::new(FakeHost::default());
    let (svc, events) = service(&h, "host-a", host.clone());
    let created = svc
        .create(request(
            "  morning check  ",
            at_trigger("in 10 minutes"),
            prompt_action("check status"),
        ))
        .unwrap();
    assert_eq!(created.name, "morning check");
    assert_eq!(created.status, AutomationStatus::Active);
    assert_eq!(created.next_due_at, Some(base + 600_000));
    assert_eq!(created.author_session_id.as_deref(), Some("sess-owner"));
    assert_eq!(svc.list().unwrap().len(), 1);
    assert_eq!(svc.get(&created.id).unwrap().unwrap(), created);
    let created_event = events.lock().unwrap()[0].clone();
    assert_eq!(created_event.kind, "automation_created");
    assert_eq!(created_event.payload["automation_id"], created.id);
    assert_eq!(created_event.payload["name"], "morning check");

    let wrong = AuthorContext {
        session_id: Some("other-session".into()),
        agent: Some("main".into()),
    };
    let right = AuthorContext {
        session_id: Some("sess-owner".into()),
        agent: Some("main".into()),
    };
    assert!(matches!(
        svc.pause(&created.id, Some(&wrong)),
        Err(CronError::AutomationUnauthorized(_))
    ));
    assert!(matches!(
        svc.delete(&created.id, Some(&wrong)),
        Err(CronError::AutomationUnauthorized(_))
    ));
    let paused = svc.pause(&created.id, Some(&right)).unwrap();
    assert_eq!(paused.status, AutomationStatus::Paused);
    let resumed = svc.resume(&created.id, Some(&right)).unwrap();
    assert_eq!(resumed.status, AutomationStatus::Active);
    let updated: Vec<String> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e.kind == "automation_updated")
        .map(|e| e.payload["change"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(updated, vec!["paused", "resumed"]);
    assert!(svc.delete(&created.id, Some(&right)).unwrap());
    assert!(!svc.delete("aut_missing", Some(&right)).unwrap());
    assert!(svc.list().unwrap().is_empty());
    let deleted = events
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|e| e.kind == "automation_deleted")
        .cloned()
        .unwrap();
    assert_eq!(deleted.payload["automation_id"], created.id);

    // Disabled service refuses creation and ticks empty.
    let disabled = AutomationService::new(
        &h.home,
        AutomationConfig {
            enabled: false,
            ..AutomationConfig::default()
        },
        h.clock.clone(),
        "host-a",
        host,
    );
    assert!(matches!(
        disabled.create(request("x", at_trigger("in 1 minute"), prompt_action("hi"))),
        Err(CronError::AutomationsDisabled)
    ));
    assert!(disabled.tick().unwrap().runs.is_empty());
}
