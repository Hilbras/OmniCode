//! Kernel search projection tests: extraction, legacy FTS migration, filters,
//! snippets, pagination, honest incomplete results, worker, around and tail.

use omnicode_kernel::index::Index;
use omnicode_kernel::limits::SEARCH_MAX_TOOL_OUTPUT_CHARS;
use omnicode_kernel::search::{REASON_SCAN_BUDGET, REASON_TIME_BUDGET, SearchLimits, SearchQuery};
use omnicode_kernel::tail_hits;
use omnicode_kernel::{SearchKind, parse_message_id};
use omnicode_protocol::{EventRecord, SessionMeta};
use serde_json::json;

fn meta(id: &str, title: &str, work_dir: &str) -> SessionMeta {
    SessionMeta {
        id: id.into(),
        title: title.into(),
        created_at: "2026-01-01T00:00:00Z".into(),
        updated_at: "2026-01-01T00:00:00Z".into(),
        main_agent: "main".into(),
        forked_from: None,
        fork_at_seq: None,
        work_dir: work_dir.into(),
        last_prompt: None,
        custom_title: false,
    }
}

fn event(session: &str, seq: u64, kind: &str, ts: i64, payload: serde_json::Value) -> EventRecord {
    let mut record = EventRecord::new(session, "main", kind, ts, payload);
    record.seq = seq;
    record.hash = format!("h-{session}-{seq}");
    record
}

#[test]
fn search_extracts_prompt_assistant_tool_only_and_bounds_output() {
    let idx = Index::open_in_memory().unwrap();
    idx.upsert_session(&meta("s1", "Alpha", "/proj")).unwrap();
    idx.insert_event(&event(
        "s1",
        1,
        "prompt_submitted",
        1_000,
        json!({"text": "needle prompt fix"}),
    ))
    .unwrap();
    idx.insert_event(&event(
        "s1",
        2,
        "assistant_message",
        2_000,
        json!({"text": "needle assistant answer", "thinking": "hidden thought"}),
    ))
    .unwrap();
    let long = format!(
        "needle tool output {} tailneedle",
        "x".repeat(SEARCH_MAX_TOOL_OUTPUT_CHARS + 50)
    );
    idx.insert_event(&event(
        "s1",
        3,
        "tool_result",
        ts_three(),
        json!({"name": "Read", "output": long}),
    ))
    .unwrap();
    idx.insert_event(&event(
        "s1",
        4,
        "note",
        4_000,
        json!({"text": "needle note hidden"}),
    ))
    .unwrap();
    let page = idx.search(&SearchQuery::new("needle")).unwrap();
    assert!(page.complete);
    assert_eq!(page.total, Some(3));
    let roles: Vec<SearchKind> = page.hits.iter().map(|hit| hit.role).collect();
    assert!(roles.contains(&SearchKind::User));
    assert!(roles.contains(&SearchKind::Assistant));
    assert!(roles.contains(&SearchKind::Tool));
    assert!(page.hits.iter().all(|hit| hit.kind != "note"));
    assert!(
        page.hits
            .iter()
            .all(|hit| !hit.snippet.contains("hidden thought"))
    );
    // Text beyond the bounded tool-output window is not indexed.
    let tail = idx.search(&SearchQuery::new("tailneedle")).unwrap();
    assert_eq!(tail.total, Some(0));
}

fn ts_three() -> i64 {
    3_000
}

#[test]
fn legacy_events_fts_schema_migrates_and_reindexes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE sessions (
                id TEXT PRIMARY KEY, title TEXT NOT NULL, created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL, main_agent TEXT NOT NULL, forked_from TEXT,
                work_dir TEXT NOT NULL DEFAULT '', last_prompt TEXT,
                custom_title INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE events (
                session_id TEXT NOT NULL, agent_id TEXT NOT NULL, seq INTEGER NOT NULL,
                kind TEXT NOT NULL, ts INTEGER NOT NULL, hash TEXT NOT NULL,
                payload TEXT NOT NULL, PRIMARY KEY (session_id, agent_id, seq)
            );
            CREATE VIRTUAL TABLE events_fts USING fts5(
                session_id UNINDEXED, agent_id UNINDEXED, seq UNINDEXED, text
            );
            "#,
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, updated_at, main_agent, work_dir)
             VALUES ('s1', 'Legacy', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 'main', '/old')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO events VALUES ('s1', 'main', 1, 'prompt_submitted', 1000, 'h1', ?1)",
            rusqlite::params![json!({"text": "migrated needle prompt"}).to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO events_fts (session_id, agent_id, seq, text)
             VALUES ('s1', 'main', 1, '{\"text\":\"migrated needle prompt\"}')",
            [],
        )
        .unwrap();
    }
    let idx = Index::open(&path).unwrap();
    assert!(idx.has_fts());
    let conn = rusqlite::Connection::open(&path).unwrap();
    let legacy: i64 = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='events_fts')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(legacy, 0, "legacy FTS table must be dropped by migration");
    drop(conn);
    let page = idx.search(&SearchQuery::new("migrated needle")).unwrap();
    assert_eq!(page.total, Some(1));
    let hit = &page.hits[0];
    assert_eq!(hit.session_id, "s1");
    assert_eq!(hit.role, SearchKind::User);
    assert_eq!(hit.session_title.as_deref(), Some("Legacy"));
    assert_eq!(hit.work_dir.as_deref(), Some("/old"));
    assert_eq!(idx.search_docs_count().unwrap(), 1);
}

#[test]
fn filters_snippets_pagination_and_empty_query() {
    let idx = Index::open_in_memory().unwrap();
    idx.upsert_session(&meta("s1", "Alpha", "/a")).unwrap();
    idx.upsert_session(&meta("s2", "Beta", "/b")).unwrap();
    idx.insert_event(&event(
        "s1",
        1,
        "prompt_submitted",
        1_000,
        json!({"text": "find needle one"}),
    ))
    .unwrap();
    idx.insert_event(&event(
        "s1",
        2,
        "prompt_submitted",
        2_000,
        json!({"text": "find needle two"}),
    ))
    .unwrap();
    idx.insert_event(&event(
        "s1",
        3,
        "tool_result",
        3_000,
        json!({"output": "find needle tool"}),
    ))
    .unwrap();
    idx.insert_event(&event(
        "s2",
        1,
        "prompt_submitted",
        4_000,
        json!({"text": "find needle beta"}),
    ))
    .unwrap();

    let first = idx
        .search(
            &SearchQuery::new("find needle")
                .with_project("/a")
                .with_window(0, 2),
        )
        .unwrap();
    assert!(first.complete);
    assert_eq!(first.total, Some(3));
    assert_eq!(first.hits.len(), 2);
    assert!(first.has_more);
    assert!(first.hits.iter().all(|hit| hit.session_id == "s1"));
    assert!(
        first
            .hits
            .iter()
            .any(|hit| hit.snippet.contains("[[needle]]"))
    );
    assert_eq!(first.hits[0].message_id, "s1:3");

    let second = idx
        .search(
            &SearchQuery::new("find needle")
                .with_project("/a")
                .with_window(2, 2),
        )
        .unwrap();
    assert_eq!(second.hits.len(), 1);
    assert_eq!(second.total, Some(3));
    assert!(!second.has_more);

    let tool = idx
        .search(&SearchQuery::new("find needle").with_kind(SearchKind::Tool))
        .unwrap();
    assert_eq!(tool.total, Some(1));
    assert_eq!(tool.hits[0].role, SearchKind::Tool);

    let window = idx
        .search(
            &SearchQuery::new("find needle")
                .with_project("/a")
                .with_time(Some(2_000), Some(3_000)),
        )
        .unwrap();
    assert_eq!(window.total, Some(2));

    let empty = idx.search(&SearchQuery::new("   ")).unwrap();
    assert!(empty.complete);
    assert!(empty.hits.is_empty());
    assert_eq!(empty.total, Some(0));
    assert!(empty.reason.is_none());
}

#[test]
fn honest_incomplete_worker_around_and_tail() {
    let dir = tempfile::tempdir().unwrap();
    let idx = Index::open(&dir.path().join("index.db")).unwrap();
    idx.upsert_session(&meta("s1", "Worker", "/w")).unwrap();
    for seq in 1..=3u64 {
        idx.insert_event(&event(
            "s1",
            seq,
            "prompt_submitted",
            1_000 * seq as i64,
            json!({"text": format!("worker needle {seq}")}),
        ))
        .unwrap();
    }
    let query = SearchQuery::new("worker needle");
    let limited = idx
        .search_with_limits(
            &query,
            SearchLimits {
                worker_threshold_docs: 100,
                max_scan_docs: 2,
                time_budget_ms: 5_000,
            },
        )
        .unwrap();
    assert!(!limited.complete);
    assert_eq!(limited.reason.as_deref(), Some(REASON_SCAN_BUDGET));
    assert_eq!(limited.total, None);
    assert!(!limited.hits.is_empty());

    let timed = idx
        .search_with_limits(
            &query,
            SearchLimits {
                worker_threshold_docs: 100,
                max_scan_docs: 100,
                time_budget_ms: 0,
            },
        )
        .unwrap();
    assert!(!timed.complete);
    assert_eq!(timed.reason.as_deref(), Some(REASON_TIME_BUDGET));
    assert!(timed.hits.is_empty());

    // Above the worker threshold the scan runs on its own connection/thread.
    let worker = idx
        .search_with_limits(
            &query,
            SearchLimits {
                worker_threshold_docs: 1,
                max_scan_docs: 100,
                time_budget_ms: 5_000,
            },
        )
        .unwrap();
    assert!(worker.complete);
    assert_eq!(worker.total, Some(3));
    assert_eq!(worker.hits.len(), 3);

    let around = idx.around("s1", 2, 1).unwrap();
    let seqs: Vec<u64> = around.iter().map(|hit| hit.seq).collect();
    assert_eq!(seqs, vec![1, 2, 3]);
    assert!(around[1].snippet.contains("worker needle 2"));

    let records = vec![
        event(
            "s1",
            4,
            "prompt_submitted",
            4_000,
            json!({"text": "live zebra"}),
        ),
        event(
            "s1",
            5,
            "assistant_message",
            5_000,
            json!({"text": "zebra reply"}),
        ),
        event("s1", 6, "note", 6_000, json!({"text": "zebra hidden"})),
    ];
    let tail = tail_hits(
        &records,
        &SearchQuery::new("zebra"),
        Some("Worker"),
        Some("/w"),
    );
    assert_eq!(tail.len(), 2);
    assert_eq!(tail[0].message_id, "s1:4");
    assert_eq!(tail[0].session_title.as_deref(), Some("Worker"));
    assert!(tail[0].snippet.contains("[[zebra]]"));
    assert_eq!(parse_message_id("s1:4"), Some(("s1".to_string(), 4)));
}
