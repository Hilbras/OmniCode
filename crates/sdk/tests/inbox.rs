//! SDK durable inbox tests (spec 0050a): admission before execution,
//! idempotency, typed conflicts, visibility and delivery events.

use std::sync::{Arc, Mutex};

use omnicode_sdk::session::{DeliveryBoundary, InboxDraft, InboxStatus};
use omnicode_sdk::{Harness, SdkError};

#[test]
fn inbox_admission_delivery_and_conflicts_through_sdk() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::open(dir.path()).unwrap();
    let handle = harness.create_session("inbox").unwrap();
    let other = harness.create_session("other").unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    handle.on_event(move |e| sink.lock().unwrap().push(e));

    let admitted = handle
        .inbox_admit(InboxDraft::user("u1", "hello durable"))
        .unwrap();
    assert!(!admitted.duplicate);
    assert!(admitted.wake);
    assert_eq!(admitted.item.status, InboxStatus::Pending);
    assert_eq!(handle.inbox_pending().unwrap().len(), 1);
    // Admission is durable but not a visible prompt yet.
    let kinds: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.kind.clone())
        .collect();
    assert_eq!(kinds, vec!["inbox_enqueued"]);
    assert!(
        handle
            .events()
            .unwrap()
            .iter()
            .all(|e| e.kind != "prompt_submitted")
    );

    // Idempotent retry is ignored (no new event / subscriber emission).
    let events_before = handle.events().unwrap().len();
    let retry = handle
        .inbox_admit(InboxDraft::user("u1", "hello durable"))
        .unwrap();
    assert!(retry.duplicate);
    assert_eq!(handle.events().unwrap().len(), events_before);
    assert_eq!(seen.lock().unwrap().len(), 1);

    // Cross-session reuse and type mismatch are typed conflicts.
    let conflict = other
        .inbox_admit(InboxDraft::user("u1", "hello durable"))
        .unwrap_err();
    assert_eq!(conflict.code, "inbox_conflict");
    assert!(matches!(
        handle
            .inbox_admit(InboxDraft::steer("u1", "hello durable"))
            .unwrap_err(),
        SdkError { ref code, .. } if code == "inbox_conflict"
    ));

    // Delivery emits the visible prompt then the consumption marker.
    let delivery = handle.inbox_deliver(DeliveryBoundary::Idle).unwrap();
    assert_eq!(delivery.len(), 1);
    assert!(handle.inbox_pending().unwrap().is_empty());
    let events = handle.events().unwrap();
    let prompt = events
        .iter()
        .find(|e| e.kind == "prompt_submitted")
        .expect("delivered prompt");
    assert_eq!(prompt.payload["text"], "hello durable");
    assert_eq!(prompt.payload["inbox_item_id"], "u1");
    let delivered = events
        .iter()
        .find(|e| e.kind == "inbox_delivered")
        .expect("delivery marker");
    assert!(delivered.seq > prompt.seq);
    assert_eq!(delivered.payload["item_id"], "u1");
    let emitted: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.kind.clone())
        .collect();
    assert_eq!(
        emitted,
        vec![
            "inbox_enqueued",
            "instructions_updated",
            "prompt_submitted",
            "inbox_delivered"
        ]
    );

    // Delivered retry returns the delivered projection.
    let after = handle
        .inbox_admit(InboxDraft::user("u1", "hello durable"))
        .unwrap();
    assert!(after.duplicate);
    assert_eq!(after.item.status, InboxStatus::Delivered);
}

#[test]
fn instruction_delta_commits_before_visible_inbox_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("AGENTS.md"), "Rule one.").unwrap();
    let harness =
        Harness::with_options(omnicode_sdk::HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("delivery").unwrap();

    handle.inbox_admit(InboxDraft::user("u1", "first")).unwrap();
    let first = handle.inbox_deliver(DeliveryBoundary::Idle).unwrap();
    assert_eq!(first.len(), 1);
    let events = handle.events().unwrap();
    let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
    let i = kinds
        .iter()
        .position(|k| *k == "instructions_updated")
        .unwrap();
    let p = kinds.iter().position(|k| *k == "prompt_submitted").unwrap();
    let d = kinds.iter().position(|k| *k == "inbox_delivered").unwrap();
    assert!(i < p && p < d, "{kinds:?}");
    let initial = &events[i];
    assert_eq!(initial.payload["initial"], true);

    // Changing AGENTS.md produces a delta committed before the next visible
    // delivery (atomic admission ordering with the delivered prompt).
    std::fs::write(work.join("AGENTS.md"), "Rule two.").unwrap();
    handle
        .inbox_admit(InboxDraft::user("u2", "second"))
        .unwrap();
    handle.inbox_deliver(DeliveryBoundary::Idle).unwrap();
    let events = handle.events().unwrap();
    let updates: Vec<&omnicode_sdk::SdkEvent> = events
        .iter()
        .filter(|e| e.kind == "instructions_updated")
        .collect();
    assert_eq!(updates.len(), 2, "{events:?}");
    let delta = updates[1];
    assert!(delta.payload["delta"]["agents"].is_string());
    assert!(
        delta.payload["text"]
            .as_str()
            .unwrap()
            .contains("Rule two."),
        "{:?}",
        delta.payload
    );
    let second_prompt = events
        .iter()
        .find(|e| e.kind == "prompt_submitted" && e.payload["text"] == "second")
        .unwrap();
    assert!(delta.seq < second_prompt.seq);
    let second_marker = events
        .iter()
        .find(|e| e.kind == "inbox_delivered" && e.payload["item_id"] == "u2")
        .unwrap();
    assert!(second_prompt.seq < second_marker.seq);
}
