//! Single-writer lock, atomic/versioned persistence, derived index and JSON
//! export (spec 0022a).

use std::fs;

use omnicode_memory::{
    INDEX_FILE, LOCK_FILE, MemoryDraft, MemoryError, MemoryIndex, MemoryScope, MemoryStore,
    MemoryStore as Store, Provenance, STORE_FILE, STORE_VERSION, TrustActor, TrustLevel,
};
use tempfile::TempDir;

fn open_store() -> (TempDir, MemoryStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path().join("memory")).unwrap();
    (dir, store)
}

fn create(store: &mut MemoryStore, content: &str, now: i64) -> String {
    store
        .create(
            MemoryDraft::new(content, MemoryScope::Global, Provenance::Agent),
            now,
        )
        .unwrap()
        .id
}

#[test]
fn store_is_versioned_atomic_with_index_and_export() {
    let (_dir, mut store) = open_store();
    let id = create(&mut store, "first fact", 10);
    let second = create(&mut store, "second fact", 20);
    store.confirm_by_user(&id, 30).unwrap();

    let store_dir = store.dir().to_path_buf();
    let store_text = fs::read_to_string(store_dir.join(STORE_FILE)).unwrap();
    let store_json: serde_json::Value = serde_json::from_str(&store_text).unwrap();
    assert_eq!(store_json["version"], STORE_VERSION);
    assert_eq!(store_json["records"].as_array().unwrap().len(), 2);
    assert!(store_json["next_seq"].as_u64().unwrap() >= 3);

    let index_text = fs::read_to_string(store_dir.join(INDEX_FILE)).unwrap();
    let index: MemoryIndex = serde_json::from_str(&index_text).unwrap();
    assert_eq!(index.version, 1);
    assert_eq!(index.entries.len(), 2);
    let first_entry = index.entries.iter().find(|entry| entry.id == id).unwrap();
    assert_eq!(first_entry.trust, TrustLevel::Trusted);
    assert_eq!(first_entry.updated_at, 30);
    assert_eq!(store.index().unwrap(), index);

    // Atomic writes leave no temp files behind.
    let leftovers: Vec<_> = fs::read_dir(&store_dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");

    let export = store.export(1234).unwrap();
    assert_eq!(export.version, STORE_VERSION);
    assert_eq!(export.exported_at, 1234);
    assert_eq!(export.records.len(), 2);
    let exported_text = store.export_json(1234).unwrap();
    let exported_json: serde_json::Value = serde_json::from_str(&exported_text).unwrap();
    assert_eq!(exported_json["version"], 1);
    assert_eq!(exported_json["exported_at"], 1234);
    assert_eq!(exported_json["records"].as_array().unwrap().len(), 2);
    let contents: Vec<_> = export
        .records
        .iter()
        .map(|record| record.content.as_str())
        .collect();
    assert_eq!(contents, vec!["first fact", "second fact"]);
    assert_eq!(export.records[1].id, second);
}

#[test]
fn second_opener_reads_and_refuses_writes_until_the_owner_closes() {
    let (_dir, mut owner) = open_store();
    let first = create(&mut owner, "written by first owner", 10);
    assert!(owner.is_writable());
    assert!(!owner.is_read_only());

    let dir = owner.dir().to_path_buf();
    let mut second = Store::open(&dir).unwrap();
    assert!(second.is_read_only());
    assert!(!second.is_writable());
    assert_eq!(
        second.get(&first).unwrap().unwrap().content,
        "written by first owner"
    );

    assert!(matches!(
        second
            .create(
                MemoryDraft::new("from second", MemoryScope::Global, Provenance::Agent),
                11
            )
            .unwrap_err(),
        MemoryError::ReadOnly
    ));
    assert!(matches!(
        second.forget(&first, "x", 12).unwrap_err(),
        MemoryError::ReadOnly
    ));
    assert!(matches!(
        second.update_content(&first, "changed", 13).unwrap_err(),
        MemoryError::ReadOnly
    ));
    assert!(matches!(
        second.set_legal_hold(&first, true, 14).unwrap_err(),
        MemoryError::ReadOnly
    ));
    assert!(matches!(
        second.delete(&first, "x", 15).unwrap_err(),
        MemoryError::ReadOnly
    ));
    assert!(matches!(
        second.confirm_by_user(&first, 16).unwrap_err(),
        MemoryError::ReadOnly
    ));
    assert!(matches!(
        second
            .promote(&first, TrustLevel::Verified, TrustActor::Host, true, 17)
            .unwrap_err(),
        MemoryError::ReadOnly
    ));
    assert!(matches!(
        second.mark_used(&first, 18).unwrap_err(),
        MemoryError::ReadOnly
    ));
    assert!(matches!(
        second.expire_due(19).unwrap_err(),
        MemoryError::ReadOnly
    ));
    assert!(matches!(
        second.refresh_evidence(&dir, 20).unwrap_err(),
        MemoryError::ReadOnly
    ));
    assert_eq!(second.list().unwrap().len(), 1);

    // The read-only opener sees the owner's later commits on each read.
    let later = create(&mut owner, "written later by first owner", 21);
    assert_eq!(second.list().unwrap().len(), 2);
    assert!(second.get(&later).unwrap().is_some());

    // Closing the owner releases the lock; a new opener becomes writable.
    owner.close();
    assert!(!dir.join(LOCK_FILE).exists());
    let mut third = Store::open(&dir).unwrap();
    assert!(third.is_writable());
    assert!(second.is_read_only());
    let third_id = create(&mut third, "written by third owner", 22);
    assert!(second.get(&third_id).unwrap().is_some());
    drop(third);
    assert!(!dir.join(LOCK_FILE).exists());
    assert!(second.is_read_only());
}

#[test]
fn stale_and_corrupt_locks_are_handled_without_panics() {
    let dir = tempfile::tempdir().unwrap();
    let store_dir = dir.path().join("memory");
    fs::create_dir_all(&store_dir).unwrap();
    let lock_path = store_dir.join(LOCK_FILE);

    // A lock owned by a dead PID is reclaimed.
    fs::write(
        &lock_path,
        serde_json::json!({
            "version": 1,
            "pid": 4_294_967_294u32,
            "token": "dead-owner",
            "acquired_at": 1
        })
        .to_string(),
    )
    .unwrap();
    let mut store = Store::open(&store_dir).unwrap();
    assert!(store.is_writable());
    let live: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&lock_path).unwrap()).unwrap();
    assert_eq!(live["pid"], std::process::id());
    create(&mut store, "after stale lock reclaim", 1);
    store.close();
    assert!(!lock_path.exists());

    // A corrupt lock file is treated as held (read-only), never deleted.
    fs::write(&lock_path, "not json").unwrap();
    let read_only = Store::open(&store_dir).unwrap();
    assert!(read_only.is_read_only());
    assert_eq!(read_only.list().unwrap().len(), 1);
    assert_eq!(fs::read_to_string(&lock_path).unwrap(), "not json");
    drop(read_only);
    fs::remove_file(&lock_path).unwrap();
    let writable = Store::open(&store_dir).unwrap();
    assert!(writable.is_writable());
}

#[test]
fn unsupported_versions_and_corrupt_json_are_typed_errors() {
    let dir = tempfile::tempdir().unwrap();
    let store_dir = dir.path().join("memory");
    fs::create_dir_all(&store_dir).unwrap();

    fs::write(
        store_dir.join(STORE_FILE),
        serde_json::json!({"version": 2, "next_seq": 1, "records": []}).to_string(),
    )
    .unwrap();
    let error = Store::open(&store_dir).unwrap_err();
    assert!(
        matches!(
            error,
            MemoryError::UnsupportedVersion {
                found: 2,
                supported: 1
            }
        ),
        "{error:?}"
    );
    // Failed open released its lock.
    assert!(!store_dir.join(LOCK_FILE).exists());

    fs::write(store_dir.join(STORE_FILE), "{not valid json").unwrap();
    let error = Store::open(&store_dir).unwrap_err();
    assert!(matches!(error, MemoryError::Json(_)), "{error:?}");
    assert!(!store_dir.join(LOCK_FILE).exists());

    fs::remove_file(store_dir.join(STORE_FILE)).unwrap();
    let mut store = Store::open(&store_dir).unwrap();
    assert!(store.is_writable());
    assert!(store.list().unwrap().is_empty());
    create(&mut store, "recovered", 1);
}

#[test]
fn open_home_and_configured_directory_resolution() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    assert_eq!(MemoryStore::resolve_dir(&home, None), home.join("memory"));
    assert_eq!(
        MemoryStore::resolve_dir(&home, Some("  ")),
        home.join("memory")
    );
    assert_eq!(
        MemoryStore::resolve_dir(&home, Some("custom-memory")),
        home.join("custom-memory")
    );
    let absolute = dir.path().join("abs-memory");
    assert_eq!(
        MemoryStore::resolve_dir(&home, Some(&absolute.to_string_lossy())),
        absolute
    );

    let mut store = MemoryStore::open_home(&home).unwrap();
    create(&mut store, "home memory", 1);
    assert!(home.join("memory").join(STORE_FILE).exists());
    assert!(home.join("memory").join(INDEX_FILE).exists());
}
