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
        vec!["inbox_enqueued", "prompt_submitted", "inbox_delivered"]
    );

    // Delivered retry returns the delivered projection.
    let after = handle
        .inbox_admit(InboxDraft::user("u1", "hello durable"))
        .unwrap();
    assert!(after.duplicate);
    assert_eq!(after.item.status, InboxStatus::Delivered);
}
