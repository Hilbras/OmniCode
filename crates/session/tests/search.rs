//! Session search integration tests: projection and full rebuild from wire
//! logs after wiping the SQLite index.

use omnicode_kernel::{SearchKind, SearchQuery};
use omnicode_session::{MAIN_AGENT, SessionStore};
use serde_json::json;

fn store() -> (tempfile::TempDir, SessionStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = SessionStore::open(dir.path().join("home")).unwrap();
    (dir, store)
}

#[test]
fn rebuild_index_rebuilds_search_docs_from_wire_logs() {
    let (dir, store) = store();
    let meta = store.create("Search history").unwrap();
    for (kind, payload) in [
        ("prompt_submitted", json!({"text": "cobalt prompt request"})),
        (
            "assistant_message",
            json!({"text": "cobalt assistant reply"}),
        ),
        (
            "tool_result",
            json!({"name": "Read", "output": "cobalt tool output"}),
        ),
        ("note", json!({"text": "cobalt hidden note"})),
    ] {
        store
            .append_event(&meta.id, MAIN_AGENT, kind, payload)
            .unwrap();
    }
    let page = store.index().search(&SearchQuery::new("cobalt")).unwrap();
    assert_eq!(page.total, Some(3));
    let roles: Vec<SearchKind> = page.hits.iter().map(|hit| hit.role).collect();
    assert!(roles.contains(&SearchKind::User));
    assert!(roles.contains(&SearchKind::Assistant));
    assert!(roles.contains(&SearchKind::Tool));

    drop(store);
    let idx_path = dir.path().join("home").join("index").join("omnicode.db");
    for suffix in ["", "-wal", "-shm"] {
        let path = format!("{}{}", idx_path.display(), suffix);
        let _ = std::fs::remove_file(path);
    }
    let store = SessionStore::open(dir.path().join("home")).unwrap();
    assert!(
        store
            .index()
            .search(&SearchQuery::new("cobalt"))
            .unwrap()
            .hits
            .is_empty()
    );
    let indexed = store.rebuild_index().unwrap();
    assert_eq!(indexed, 5);
    let page = store.index().search(&SearchQuery::new("cobalt")).unwrap();
    assert_eq!(page.total, Some(3));
    assert!(page.complete);
    // Legacy compatibility helper reads through the same search layer.
    let events = store.index().search_events("cobalt", 10).unwrap();
    assert_eq!(events.len(), 3);
    assert!(events.iter().all(|event| event.kind != "note"));

    // A second rebuild replaces rather than duplicates search documents.
    let indexed_again = store.rebuild_index().unwrap();
    assert_eq!(indexed_again, 5);
    assert_eq!(store.index().search_docs_count().unwrap(), 3);
    assert_eq!(
        store
            .index()
            .search(&SearchQuery::new("cobalt"))
            .unwrap()
            .total,
        Some(3)
    );
}
