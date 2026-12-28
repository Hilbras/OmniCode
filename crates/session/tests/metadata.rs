//! Session metadata tests: work dir, auto-title from the first prompt,
//! `last_prompt` sanitization, explicit custom titles, `updated_at` touch,
//! delete and legacy database migration.

use omnicode_session::{MAIN_AGENT, SessionStore};

fn store() -> (tempfile::TempDir, SessionStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = SessionStore::open(dir.path().join("home")).unwrap();
    (dir, store)
}

#[test]
fn create_in_records_work_dir_and_prompt_autotitles() {
    let (_dir, store) = store();
    let meta = store.create_in("New Session", "/tmp/project").unwrap();
    assert_eq!(meta.work_dir, "/tmp/project");
    assert!(!meta.custom_title);
    assert!(meta.last_prompt.is_none());

    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "prompt_submitted",
            serde_json::json!({"text": "  fix   the parser\nplease "}),
        )
        .unwrap();
    let after = store.open_session(&meta.id).unwrap();
    assert_eq!(after.title, "fix the parser please");
    assert_eq!(after.last_prompt.as_deref(), Some("fix the parser please"));

    // A later prompt updates last_prompt but keeps the replaceable title.
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "prompt_submitted",
            serde_json::json!({"text": "now add tests"}),
        )
        .unwrap();
    let after = store.open_session(&meta.id).unwrap();
    assert_eq!(after.title, "fix the parser please");
    assert_eq!(after.last_prompt.as_deref(), Some("now add tests"));
}

#[test]
fn custom_title_is_not_overwritten_by_auto_title() {
    let (_dir, store) = store();
    let meta = store.create_in("New Session", "/tmp/p").unwrap();
    store.set_custom_title(&meta.id, "Release notes").unwrap();
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "prompt_submitted",
            serde_json::json!({"text": "write the changelog"}),
        )
        .unwrap();
    let after = store.open_session(&meta.id).unwrap();
    assert_eq!(after.title, "Release notes");
    assert!(after.custom_title);
    assert_eq!(after.last_prompt.as_deref(), Some("write the changelog"));
    // rename also marks custom
    store.rename(&meta.id, "Final title").unwrap();
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "prompt_submitted",
            serde_json::json!({"text": "another"}),
        )
        .unwrap();
    assert_eq!(store.open_session(&meta.id).unwrap().title, "Final title");
}

#[test]
fn prompt_metadata_redacts_secrets_and_caps_length() {
    let (_dir, store) = store();
    let meta = store.create_in("New Session", "/tmp/p").unwrap();
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "prompt_submitted",
            serde_json::json!({"text": "use api_key=sk-abcdef1234567890 and Authorization: Bearer secret-token to call"}),
        )
        .unwrap();
    let after = store.open_session(&meta.id).unwrap();
    let prompt = after.last_prompt.unwrap();
    assert!(!prompt.contains("sk-abcdef"), "{prompt}");
    assert!(!prompt.contains("secret-token"), "{prompt}");
    assert!(prompt.contains("[redacted]"), "{prompt}");
    // Long prompts keep title <= 200 chars and last_prompt <= 4000.
    let meta2 = store.create_in("New Session", "/tmp/p").unwrap();
    let long = "x".repeat(5000);
    store
        .append_event(
            &meta2.id,
            MAIN_AGENT,
            "prompt_submitted",
            serde_json::json!({"text": long}),
        )
        .unwrap();
    let after2 = store.open_session(&meta2.id).unwrap();
    assert_eq!(after2.title.chars().count(), 200);
    assert_eq!(after2.last_prompt.unwrap().chars().count(), 4000);
}

#[test]
fn events_touch_updated_at_and_delete_removes_session() {
    let (_dir, store) = store();
    let meta = store.create_in("New Session", "/tmp/p").unwrap();
    let created = meta.updated_at.clone();
    // Ensure the clock moves at least one second for the RFC 3339 comparison.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    store
        .append_event(&meta.id, MAIN_AGENT, "note", serde_json::json!({"x": 1}))
        .unwrap();
    let after = store.open_session(&meta.id).unwrap();
    assert!(
        after.updated_at > created,
        "{} vs {created}",
        after.updated_at
    );

    // Fork copies work_dir/last_prompt and keeps a custom title.
    let fork = store.fork(&meta.id, None).unwrap();
    assert_eq!(fork.work_dir, "/tmp/p");
    assert_eq!(store.list().unwrap().len(), 2);

    store.delete(&fork.id).unwrap();
    assert!(store.open_session(&fork.id).is_err());
    assert_eq!(store.list().unwrap().len(), 1);
    // Deleting a missing session is a typed not-found error.
    assert!(store.delete("s-missing").is_err());
}

#[test]
fn legacy_index_without_new_columns_migrates_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(home.join("index")).unwrap();
    let db = home.join("index").join("omnicode.db");
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE sessions (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                main_agent TEXT NOT NULL,
                forked_from TEXT
            );
            "#,
        )
        .unwrap();
    }
    // SessionStore::open runs the migration, then create works.
    let store = SessionStore::open(&home).unwrap();
    let meta = store.create_in("After migrate", "/tmp/w").unwrap();
    assert_eq!(meta.work_dir, "/tmp/w");
    let listed = store.open_session(&meta.id).unwrap();
    assert_eq!(listed.work_dir, "/tmp/w");
}
