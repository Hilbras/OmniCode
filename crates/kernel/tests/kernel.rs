//! Kernel acceptance tests: hash chain, corrupt-tail repair, index/search, CAS, replay.

use std::fs::OpenOptions;
use std::io::Write;

use omnicode_kernel::cas::BlobStore;
use omnicode_kernel::index::Index;
use omnicode_kernel::wire::{WireLog, read_records};
use omnicode_kernel::{Replay, chain};
use omnicode_protocol::EventRecord;

fn rec(kind: &str, payload: serde_json::Value) -> EventRecord {
    EventRecord::new("s-1", "main", kind, 1_700_000_000_000, payload)
}

#[test]
fn append_seals_chain_and_links_records() {
    let dir = tempfile::tempdir().unwrap();
    let log = WireLog::new(dir.path().join("wire.jsonl"));
    let r1 = log
        .append(rec("session_created", serde_json::json!({"title":"t"})))
        .unwrap();
    let r2 = log
        .append(rec("prompt_submitted", serde_json::json!({"text":"hi"})))
        .unwrap();
    assert_eq!(r1.seq, 1);
    assert_eq!(r1.prev, "");
    assert_eq!(r2.seq, 2);
    assert_eq!(r2.prev, r1.hash);
    assert!(chain::links(&r1, 1, ""));
    assert!(chain::links(&r2, 2, &r1.hash));
    assert_eq!(read_records(log.path()).unwrap().len(), 2);
}

#[test]
fn scan_stops_at_corrupt_tail_and_repair_truncates_with_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wire.jsonl");
    let log = WireLog::new(&path);
    log.append(rec("session_created", serde_json::json!({})))
        .unwrap();
    log.append(rec("note", serde_json::json!({"n":1}))).unwrap();
    {
        let mut f = OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(b"{\"v\":1,\"seq\":3,BROKEN").unwrap();
    }
    let scan = log.scan().unwrap();
    assert_eq!(scan.records.len(), 2);
    assert_eq!(scan.dropped_tail, 1);
    log.repair_to(scan.valid_bytes).unwrap();
    assert_eq!(read_records(&path).unwrap().len(), 2);
    let baks: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".bak-"))
        .collect();
    assert_eq!(baks.len(), 1, "repair must keep a backup");
    // Appending after repair continues the chain.
    let r3 = log.append(rec("note", serde_json::json!({"n":2}))).unwrap();
    assert_eq!(r3.seq, 3);
}

#[test]
fn tampered_hash_breaks_chain_and_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wire.jsonl");
    let log = WireLog::new(&path);
    let r1 = log
        .append(rec("session_created", serde_json::json!({})))
        .unwrap();
    let r2 = log.append(rec("note", serde_json::json!({"x":1}))).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let tampered = text.replacen("\"x\":1", "\"x\":2", 1);
    std::fs::write(&path, tampered).unwrap();
    let scan = log.scan().unwrap();
    assert_eq!(scan.records.len(), 1, "tampered record must be rejected");
    assert_eq!(scan.records[0].hash, r1.hash);
    assert_ne!(r2.hash, r1.hash);
}

#[test]
fn index_projects_and_searches_events_via_fts() {
    let idx = Index::open_in_memory().unwrap();
    let meta = omnicode_protocol::SessionMeta {
        id: "s-1".into(),
        title: "Test".into(),
        created_at: "2026-01-01T00:00:00Z".into(),
        updated_at: "2026-01-01T00:00:00Z".into(),
        main_agent: "main".into(),
        forked_from: None,
        fork_at_seq: None,
        work_dir: String::new(),
        last_prompt: None,
        custom_title: false,
    };
    idx.upsert_session(&meta).unwrap();
    let mut r = rec(
        "prompt_submitted",
        serde_json::json!({"text":"fix the flaky parser test"}),
    );
    r.seq = 1;
    r.hash = "h1".into();
    idx.insert_event(&r).unwrap();
    assert_eq!(idx.event_count().unwrap(), 1);
    let hits = idx.search_events("flaky parser", 10).unwrap();
    assert!(!hits.is_empty());
    assert!(hits[0].payload.to_string().contains("flaky"));
    assert_eq!(idx.list_sessions().unwrap().len(), 1);
    assert!(idx.get_session("s-1").unwrap().is_some());
}

#[test]
fn blob_store_is_content_addressed_and_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let cas = BlobStore::new(dir.path().join("blobs"));
    let h1 = cas.put(b"hello omnicode").unwrap();
    let h2 = cas.put(b"hello omnicode").unwrap();
    assert_eq!(h1, h2);
    assert_eq!(h1, blake3::hash(b"hello omnicode").to_hex().to_string());
    assert_eq!(cas.get(&h1).unwrap(), b"hello omnicode");
    assert!(cas.has(&h1));
}

#[test]
fn replay_folds_turn_approvals_and_rename() {
    let mk = |seq: u64, kind: &str, payload: serde_json::Value, prev: &str| {
        let mut r = rec(kind, payload);
        chain::seal(&mut r, seq, prev);
        r
    };
    let r1 = mk(1, "session_created", serde_json::json!({"title":"t"}), "");
    let r2 = mk(2, "prompt_submitted", serde_json::json!({}), &r1.hash);
    let r3 = mk(
        3,
        "approval_requested",
        serde_json::json!({"approval_id":"a1"}),
        &r2.hash,
    );
    let r4 = mk(
        4,
        "session_renamed",
        serde_json::json!({"title":"new"}),
        &r3.hash,
    );
    let r5 = mk(
        5,
        "approval_decided",
        serde_json::json!({"approval_id":"a1"}),
        &r4.hash,
    );
    let replay = Replay::new(vec![r1, r2, r3, r4, r5]);
    let state = replay.fold(None).unwrap();
    assert_eq!(state.turn, 1);
    assert_eq!(state.title.as_deref(), Some("new"));
    assert!(state.pending_approvals.is_empty());
    assert_eq!(state.events, 5);
    let early = replay.fold(Some(3)).unwrap();
    assert_eq!(early.pending_approvals, vec!["a1".to_string()]);
    assert_eq!(early.title.as_deref(), Some("t"));
}

#[test]
fn utc_formatter_is_correct_for_known_instants() {
    assert_eq!(omnicode_kernel::utc_rfc3339(0), "1970-01-01T00:00:00Z");
    assert_eq!(
        omnicode_kernel::utc_rfc3339(1_700_000_000_000),
        "2023-11-14T22:13:20Z"
    );
}
