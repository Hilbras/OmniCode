//! Session manager acceptance tests.

use omnicode_session::{MAIN_AGENT, SessionStore};

fn store() -> (tempfile::TempDir, SessionStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = SessionStore::open(dir.path().join("home")).unwrap();
    (dir, store)
}

#[test]
fn create_show_list_search_flow() {
    let (_dir, store) = store();
    let meta = store.create("First session").unwrap();
    assert!(meta.id.starts_with("s-"));
    let meta = store.rename(&meta.id, "Renamed").unwrap();
    assert_eq!(meta.title, "Renamed");
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "prompt_submitted",
            serde_json::json!({"text":"hello world"}),
        )
        .unwrap();
    let state = store.replay(&meta.id, MAIN_AGENT, None).unwrap();
    assert_eq!(state.turn, 1);
    assert_eq!(state.title.as_deref(), Some("Renamed"));
    let hits = store.index().search_events("hello world", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(store.list().unwrap().len(), 1);
    assert!(store.open_session(&meta.id).is_ok());
}

#[test]
fn fork_copies_prefix_and_links_parent() {
    let (_dir, store) = store();
    let meta = store.create("Parent").unwrap();
    for i in 0..3 {
        store
            .append_event(&meta.id, MAIN_AGENT, "note", serde_json::json!({"n": i}))
            .unwrap();
    }
    let fork = store.fork(&meta.id, Some(2)).unwrap();
    assert_eq!(fork.forked_from.as_deref(), Some(meta.id.as_str()));
    let parent_records = store.records(&meta.id, MAIN_AGENT).unwrap();
    let fork_records = store.records(&fork.id, MAIN_AGENT).unwrap();
    // 2 copied records + session_forked marker
    assert_eq!(fork_records.len(), 3);
    assert_eq!(fork_records[0].payload, parent_records[0].payload);
    assert_eq!(fork_records[1].payload, parent_records[1].payload);
    assert_eq!(fork_records[2].kind, "session_forked");
    // Chains are valid and per-session sequential.
    for (i, r) in fork_records.iter().enumerate() {
        assert_eq!(r.seq as usize, i + 1);
        assert_eq!(r.session_id, fork.id);
    }
}

#[test]
fn undo_records_marker_and_decrements_turn() {
    let (_dir, store) = store();
    let meta = store.create("U").unwrap();
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "prompt_submitted",
            serde_json::json!({}),
        )
        .unwrap();
    store.undo(&meta.id).unwrap();
    let state = store.replay(&meta.id, MAIN_AGENT, None).unwrap();
    assert_eq!(state.turn, 0);
    let kinds: Vec<String> = store
        .records(&meta.id, MAIN_AGENT)
        .unwrap()
        .into_iter()
        .map(|r| r.kind)
        .collect();
    assert!(kinds.contains(&"session_undone".to_string()));
}

#[test]
fn export_import_roundtrip_preserves_events() {
    let (_dir, store) = store();
    let meta = store.create("Export me").unwrap();
    store
        .append_event(&meta.id, MAIN_AGENT, "note", serde_json::json!({"k":"v"}))
        .unwrap();
    let doc = store.export(&meta.id).unwrap();
    assert_eq!(doc["format"], "omnicode.session/1");
    let imported = store.import(&doc).unwrap();
    assert_ne!(imported.id, meta.id);
    let records = store.records(&imported.id, MAIN_AGENT).unwrap();
    assert_eq!(records.len(), 2);
    assert!(records.iter().any(|r| r.kind == "note"));
    let state = store.replay(&imported.id, MAIN_AGENT, None).unwrap();
    assert_eq!(state.events, 2);
}

#[test]
fn rebuild_index_recovers_sessions_and_events_from_wire_logs() {
    let (dir, store) = store();
    let meta = store.create("Rebuild").unwrap();
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "prompt_submitted",
            serde_json::json!({"text":"alpha beta"}),
        )
        .unwrap();
    drop(store);
    // Wipe the index file, reopen, rebuild.
    let idx_path = dir.path().join("home").join("index").join("omnicode.db");
    for suffix in ["", "-wal", "-shm"] {
        let p = format!("{}{}", idx_path.display(), suffix);
        let _ = std::fs::remove_file(p);
    }
    let store = SessionStore::open(dir.path().join("home")).unwrap();
    assert!(store.list().unwrap().is_empty());
    let n = store.rebuild_index().unwrap();
    assert_eq!(n, 2); // session_created + prompt_submitted
    assert_eq!(store.list().unwrap().len(), 1);
    let hits = store.index().search_events("alpha", 10).unwrap();
    assert_eq!(hits.len(), 1);
}

#[test]
fn invalid_identifiers_are_rejected() {
    assert!(omnicode_protocol::SessionId::parse("../etc").is_err());
    assert!(omnicode_protocol::SessionId::parse("..").is_err());
    assert!(omnicode_protocol::AgentId::parse("a/b").is_err());
    assert!(omnicode_protocol::AgentId::parse("main").is_ok());
}

#[test]
fn move_to_updates_metadata_and_records_event() {
    let (_dir, store) = store();
    let meta = store.create_in("Move", "/old").unwrap();
    let moved = store.move_to(&meta.id, "/new").unwrap();
    assert_eq!(moved.work_dir, "/new");
    assert_eq!(store.open_session(&meta.id).unwrap().work_dir, "/new");
    let records = store.records(&meta.id, MAIN_AGENT).unwrap();
    let event = records.iter().find(|r| r.kind == "session_moved").unwrap();
    assert_eq!(event.payload["work_dir"], "/new");
}
