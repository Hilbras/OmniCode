//! Durable inbox state-machine tests (spec 0050a): admission, idempotency and
//! typed conflicts, steer/queue/control boundaries, visibility and rebuild.

use omnicode_kernel::KernelError;
use omnicode_protocol::InboxKind;
use omnicode_session::SessionStore;
use omnicode_session::inbox::{DeliveryBoundary, InboxDraft, InboxItem, InboxStatus};
use serde_json::json;

fn setup() -> (tempfile::TempDir, SessionStore, String) {
    let dir = tempfile::tempdir().unwrap();
    let store = SessionStore::open(dir.path().join("home")).unwrap();
    let meta = store.create("inbox").unwrap();
    (dir, store, meta.id)
}

#[test]
fn admission_is_idempotent_and_conflicts_are_typed() {
    let (_dir, store, sid) = setup();
    let other = store.create("other").unwrap().id;

    let first = store
        .inbox_admit(&sid, InboxDraft::user("item-1", "hello"))
        .unwrap();
    assert!(!first.duplicate);
    assert!(first.wake);
    assert_eq!(first.item.kind, InboxKind::User);
    assert_eq!(first.item.status, InboxStatus::Pending);
    assert_eq!(
        first.enqueued_event.as_ref().unwrap().kind,
        "inbox_enqueued"
    );
    let events_before = store.records(&sid, "main").unwrap().len();

    // Identical retry: first wins, no new event.
    let retry = store
        .inbox_admit(&sid, InboxDraft::user("item-1", "ignored retry"))
        .unwrap();
    assert!(retry.duplicate);
    assert!(!retry.wake);
    assert!(retry.enqueued_event.is_none());
    assert_eq!(store.records(&sid, "main").unwrap().len(), events_before);
    assert_eq!(store.inbox_pending(&sid).unwrap().len(), 1);

    // Same item id with a different kind in the same session: conflict.
    let err = store
        .inbox_admit(&sid, InboxDraft::steer("item-1", "hello"))
        .unwrap_err();
    match err {
        KernelError::InboxConflict {
            item_id,
            existing_session,
            existing_kind,
            requested_session,
            requested_kind,
        } => {
            assert_eq!(item_id, "item-1");
            assert_eq!(existing_session, sid);
            assert_eq!(existing_kind, "user");
            assert_eq!(requested_session, sid);
            assert_eq!(requested_kind, "steer");
        }
        other => panic!("expected inbox conflict, got {other:?}"),
    }

    // Same item id in another session: conflict.
    let err = store
        .inbox_admit(&other, InboxDraft::user("item-1", "hello"))
        .unwrap_err();
    assert!(matches!(
        err,
        KernelError::InboxConflict {
            existing_session,
            requested_session,
            ..
        } if existing_session == sid && requested_session == other
    ));

    // resume:false records without waking.
    let dormant = store
        .inbox_admit(
            &sid,
            InboxDraft::synthetic("item-2", "background note").with_resume(false),
        )
        .unwrap();
    assert!(!dormant.wake);
    assert!(!dormant.item.resume);
    assert_eq!(dormant.item.kind, InboxKind::Synthetic);

    // Visible kinds require non-empty text; ids are validated.
    assert!(matches!(
        store
            .inbox_admit(&sid, InboxDraft::steer("item-3", "   "))
            .unwrap_err(),
        KernelError::InvalidState(_)
    ));
    assert!(matches!(
        store
            .inbox_admit(&sid, InboxDraft::steer("../escape", "x"))
            .unwrap_err(),
        KernelError::InvalidState(_)
    ));
}

#[test]
fn step_boundary_steers_in_order_and_stops_before_control() {
    let (_dir, store, sid) = setup();
    for draft in [
        InboxDraft::queue("q1", "queued one"),
        InboxDraft::steer("s1", "steer one"),
        InboxDraft::steer("s2", "steer two"),
        InboxDraft::compaction_control("c1", json!({"reason": "window"})),
        InboxDraft::steer("s3", "steer three"),
    ] {
        store.inbox_admit(&sid, draft).unwrap();
    }

    let step = store.inbox_deliver(&sid, DeliveryBoundary::Step).unwrap();
    let step_ids: Vec<&str> = step.items.iter().map(|d| d.item.item_id.as_str()).collect();
    assert_eq!(step_ids, vec!["s1", "s2"]);
    assert!(step.promotes_user_input());
    for delivered in &step.items {
        assert_eq!(delivered.item.status, InboxStatus::Delivered);
        assert_eq!(delivered.item.delivered_seq, Some(delivered.event.seq));
        assert_eq!(delivered.event.kind, "inbox_delivered");
        let visible = delivered.visible_event.as_ref().unwrap();
        assert_eq!(visible.kind, "steer_delivered");
        assert_eq!(visible.payload["inbox_item_id"], delivered.item.item_id);
        assert!(
            visible.seq < delivered.event.seq,
            "visible message must precede its delivery marker"
        );
    }

    // Control is next: delivered alone, never as a visible message.
    let control = store.inbox_deliver(&sid, DeliveryBoundary::Step).unwrap();
    assert_eq!(control.len(), 1);
    assert_eq!(control.items[0].item.item_id, "c1");
    assert!(control.items[0].visible_event.is_none());
    assert_eq!(control.items[0].event.kind, "inbox_delivered");
    assert_eq!(control.items[0].event.payload["kind"], "compaction_control");
    assert_eq!(
        control.items[0].event.payload["control"]["reason"],
        "window"
    );
    assert!(!control.promotes_user_input());

    // Following step delivers the steer behind the control; queue still waits.
    let step2 = store.inbox_deliver(&sid, DeliveryBoundary::Step).unwrap();
    assert_eq!(step2.len(), 1);
    assert_eq!(step2.items[0].item.item_id, "s3");

    // Idle delivers the queued item.
    let idle = store.inbox_deliver(&sid, DeliveryBoundary::Idle).unwrap();
    assert_eq!(idle.len(), 1);
    assert_eq!(idle.items[0].item.item_id, "q1");
    let visible = idle.items[0].visible_event.as_ref().unwrap();
    assert_eq!(visible.kind, "prompt_submitted");
    assert_eq!(visible.payload["text"], "queued one");
    assert!(idle.promotes_user_input());
    assert!(store.inbox_pending(&sid).unwrap().is_empty());
}

#[test]
fn idle_boundary_delivers_one_queue_then_steers_that_arrived() {
    let (_dir, store, sid) = setup();
    store
        .inbox_admit(&sid, InboxDraft::queue("q1", "first queued"))
        .unwrap();
    store
        .inbox_admit(&sid, InboxDraft::queue("q2", "second queued"))
        .unwrap();

    let idle1 = store.inbox_deliver(&sid, DeliveryBoundary::Idle).unwrap();
    let first_ids: Vec<&str> = idle1
        .items
        .iter()
        .map(|d| d.item.item_id.as_str())
        .collect();
    assert_eq!(first_ids, vec!["q1"]);

    // A steer arrives while q2 is still queued.
    store
        .inbox_admit(&sid, InboxDraft::steer("s1", "late steer"))
        .unwrap();
    let idle2 = store.inbox_deliver(&sid, DeliveryBoundary::Idle).unwrap();
    let second_ids: Vec<&str> = idle2
        .items
        .iter()
        .map(|d| d.item.item_id.as_str())
        .collect();
    assert_eq!(second_ids, vec!["q2", "s1"]);
    assert_eq!(
        idle2.items[0].visible_event.as_ref().unwrap().kind,
        "prompt_submitted"
    );
    assert_eq!(
        idle2.items[1].visible_event.as_ref().unwrap().kind,
        "steer_delivered"
    );
    assert!(store.inbox_pending(&sid).unwrap().is_empty());
}

#[test]
fn pending_items_are_invisible_until_delivered_and_controls_never_visible() {
    let (_dir, store, sid) = setup();
    store
        .inbox_admit(&sid, InboxDraft::move_control("m1", json!({"to": "/work"})))
        .unwrap();
    store
        .inbox_admit(&sid, InboxDraft::user("u1", "hello user"))
        .unwrap();
    store
        .inbox_admit(&sid, InboxDraft::synthetic("y1", "sys note"))
        .unwrap();

    let before = store.records(&sid, "main").unwrap();
    assert!(
        before
            .iter()
            .all(|r| r.kind != "prompt_submitted" && r.kind != "steer_delivered"),
        "pending items must not be visible messages"
    );
    assert_eq!(
        before.iter().filter(|r| r.kind == "inbox_enqueued").count(),
        3
    );

    // The move control is first: it forms the boundary and stops the batch.
    let delivery = store.inbox_deliver(&sid, DeliveryBoundary::Idle).unwrap();
    assert_eq!(delivery.len(), 1);
    assert_eq!(delivery.items[0].item.item_id, "m1");
    assert!(delivery.items[0].visible_event.is_none());
    assert_eq!(delivery.items[0].event.payload["control"]["to"], "/work");

    let after_control = store.records(&sid, "main").unwrap();
    assert_eq!(
        after_control
            .iter()
            .filter(|r| r.kind == "prompt_submitted")
            .count(),
        0
    );

    let visible = store.inbox_deliver(&sid, DeliveryBoundary::Idle).unwrap();
    assert_eq!(visible.len(), 2);
    let user_ev = visible.items[0].visible_event.as_ref().unwrap();
    assert_eq!(user_ev.kind, "prompt_submitted");
    assert_eq!(user_ev.payload["text"], "hello user");
    assert_eq!(user_ev.payload["inbox_item_id"], "u1");
    let synth_ev = visible.items[1].visible_event.as_ref().unwrap();
    assert_eq!(synth_ev.kind, "prompt_submitted");
    assert_eq!(synth_ev.payload["synthetic"], true);
    assert_eq!(synth_ev.payload["source"], "inbox");
    assert_eq!(synth_ev.payload["inbox_item_id"], "y1");
    assert!(store.inbox_pending(&sid).unwrap().is_empty());
}

#[test]
fn external_steer_delivery_consumes_the_row() {
    let (_dir, store, sid) = setup();
    store
        .inbox_admit(&sid, InboxDraft::steer("st1", "steer text"))
        .unwrap();
    let visible = store
        .append_event(
            &sid,
            "main",
            "steer_delivered",
            json!({"text": "steer text", "inbox_item_id": "st1"}),
        )
        .unwrap();
    assert_eq!(visible.kind, "steer_delivered");
    let marker = store.inbox_mark_delivered(&sid, "st1").unwrap().unwrap();
    assert_eq!(marker.kind, "inbox_delivered");
    assert!(marker.seq > visible.seq);
    assert!(store.inbox_pending(&sid).unwrap().is_empty());
    // Second mark is a no-op; retry admission returns the delivered item.
    assert!(store.inbox_mark_delivered(&sid, "st1").unwrap().is_none());
    let retry = store
        .inbox_admit(&sid, InboxDraft::steer("st1", "again"))
        .unwrap();
    assert!(retry.duplicate);
    assert_eq!(retry.item.status, InboxStatus::Delivered);
}

#[test]
fn projection_rebuilds_from_wire_logs() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let (sid, delivered_id) = {
        let store = SessionStore::open(&home).unwrap();
        let sid = store.create("rebuild").unwrap().id;
        store
            .inbox_admit(&sid, InboxDraft::steer("s1", "steer"))
            .unwrap();
        store
            .inbox_admit(&sid, InboxDraft::queue("q1", "queued"))
            .unwrap();
        let step = store.inbox_deliver(&sid, DeliveryBoundary::Step).unwrap();
        assert_eq!(step.len(), 1);
        assert_eq!(step.items[0].item.item_id, "s1");
        (sid, "s1")
    };
    let db = home.join("index").join("omnicode.db");
    for suffix in ["", "-wal", "-shm"] {
        let path = format!("{}{}", db.display(), suffix);
        let _ = std::fs::remove_file(path);
    }
    let store = SessionStore::open(&home).unwrap();
    store.rebuild_index().unwrap();
    let pending = store.inbox_pending(&sid).unwrap();
    let pending_ids: Vec<&str> = pending.iter().map(|i| i.item_id.as_str()).collect();
    assert_eq!(pending_ids, vec!["q1"]);
    let retry = store
        .inbox_admit(&sid, InboxDraft::steer(delivered_id, "retry"))
        .unwrap();
    assert!(retry.duplicate);
    assert_eq!(retry.item.status, InboxStatus::Delivered);
}

#[test]
fn delivery_selection_is_pure_over_enqueue_order() {
    let item = |item_id: &str, kind: InboxKind| InboxItem {
        session_id: "s".into(),
        item_id: item_id.into(),
        kind,
        text: Some("t".into()),
        payload: json!({}),
        resume: true,
        seq: 1,
        status: InboxStatus::Pending,
        delivered_seq: None,
    };
    let pending = vec![
        item("q1", InboxKind::Queue),
        item("s1", InboxKind::Steer),
        item("c1", InboxKind::CompactionControl),
        item("s2", InboxKind::Steer),
    ];
    assert_eq!(
        omnicode_session::inbox::select_delivery(&pending, DeliveryBoundary::Step),
        vec![1]
    );
    assert_eq!(
        omnicode_session::inbox::select_delivery(&pending, DeliveryBoundary::Idle),
        vec![0, 1]
    );
}
