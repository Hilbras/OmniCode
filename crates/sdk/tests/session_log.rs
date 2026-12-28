//! Session durable log follow tests (spec 0050b): exclusive cursor, sync
//! marker at watermark, live-only deltas excluded from replay.

use std::time::Duration;

use omnicode_sdk::Harness;
use serde_json::json;

#[test]
fn log_after_replays_exclusively_and_follow_syncs_at_watermark() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::open(dir.path()).unwrap();
    let handle = harness.create_session("log").unwrap();
    let first_note = handle.append_event("note", json!({"n": 1})).unwrap();
    handle.emit_ephemeral("assistant_delta", json!({"text": "not durable"}));

    // Non-following replay: durable events only, no sync marker, no live.
    let before = handle.log_after(0, false).unwrap();
    assert!(!before.following);
    assert!(before.sync_marker.is_none());
    assert!(before.live.is_none());
    let kinds: Vec<&str> = before.replay.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, vec!["session_created", "note"]);
    assert_eq!(before.watermark, first_note.seq);
    assert!(before.replay.iter().all(|e| e.kind != "assistant_delta"));

    // Exclusive cursor: only events after the supplied sequence.
    let second_note = handle.append_event("note", json!({"n": 2})).unwrap();
    let page = handle.log_after(first_note.seq, false).unwrap();
    assert_eq!(page.replay.len(), 1);
    assert_eq!(page.replay[0].seq, second_note.seq);
    let empty = handle.log_after(second_note.seq, false).unwrap();
    assert!(empty.replay.is_empty());
    assert_eq!(empty.watermark, second_note.seq);

    // Follow: replay snapshot + one sync marker at the captured watermark.
    let follower = handle.log_after(0, true).unwrap();
    assert!(follower.following);
    let marker = follower.sync_marker.as_ref().expect("sync marker");
    assert_eq!(marker.kind, "log_sync");
    assert_eq!(marker.seq, follower.watermark);
    assert_eq!(follower.watermark, second_note.seq);
    assert_eq!(marker.payload["after"], 0);
    assert_eq!(marker.payload["watermark"], second_note.seq);
    assert_eq!(marker.payload["replay_count"], 3);
    assert_eq!(marker.payload["following"], true);
    let snapshot = follower.snapshot();
    let snap_kinds: Vec<&str> = snapshot.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(
        snap_kinds,
        vec!["session_created", "note", "note", "log_sync"]
    );
    assert!(snapshot[..3].windows(2).all(|w| w[0].seq < w[1].seq));
    assert_eq!(snapshot.last().unwrap().seq, follower.watermark);

    // Live durable and live-only events arrive after the marker; replay
    // never carries live-only deltas.
    let live_note = handle.append_event("note", json!({"n": 3})).unwrap();
    handle.emit_ephemeral("assistant_delta", json!({"text": "live delta"}));
    let live = follower.drain_live();
    assert!(
        live.iter()
            .any(|e| e.kind == "note" && e.seq == live_note.seq)
    );
    assert!(
        live.iter()
            .any(|e| e.kind == "assistant_delta" && e.seq == 0)
    );
    assert!(follower.replay.iter().all(|e| e.kind != "assistant_delta"));
    // No duplicate replay of events at or before the watermark.
    assert!(
        live.iter()
            .all(|e| e.seq == 0 || e.seq > follower.watermark)
    );

    // recv_live blocks for the next event in order.
    let next_note = handle.append_event("note", json!({"n": 4})).unwrap();
    let got = follower
        .recv_live(Duration::from_secs(2))
        .expect("live event");
    assert_eq!(got.kind, "note");
    assert_eq!(got.seq, next_note.seq);
    assert!(follower.recv_live(Duration::from_millis(20)).is_none());

    // Dropping the follower unsubscribes cleanly.
    drop(follower);
    handle.append_event("note", json!({"n": 5})).unwrap();
    let tail = handle.log_after(second_note.seq, false).unwrap();
    assert_eq!(tail.replay.len(), 3);
}
