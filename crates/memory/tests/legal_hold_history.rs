//! Legal hold blocks destructive mutations but not reads; forget keeps a
//! history pre-image; history is capped at 20 pre-images (spec 0022a).

use omnicode_memory::{
    MemoryDraft, MemoryError, MemoryScope, MemoryStatus, MemoryStore, Provenance, Retention,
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
fn legal_hold_blocks_destructive_mutations_but_not_reads() {
    let (_dir, mut store) = open_store();
    let id = create(&mut store, "held incident note", 10);
    let successor = create(&mut store, "replacement note", 11);
    let held_ephemeral = store
        .create(
            MemoryDraft::new(
                "held ephemeral note",
                MemoryScope::Global,
                Provenance::Agent,
            )
            .with_retention(Retention::Ephemeral)
            .with_expires_at(Some(20)),
            12,
        )
        .unwrap()
        .id;

    let held = store.set_legal_hold(&id, true, 100).unwrap();
    assert!(held.legal_hold);
    assert_eq!(held.updated_at, 100);
    let history = store.history(&id).unwrap();
    assert_eq!(history.len(), 1);
    assert!(!history[0].record.legal_hold);
    assert_eq!(history[0].reason, "legal hold: set");
    // Setting an identical hold is a no-op with no extra pre-image.
    let again = store.set_legal_hold(&id, true, 101).unwrap();
    assert_eq!(again.updated_at, 100);
    assert_eq!(store.history(&id).unwrap().len(), 1);

    // Reads (get/list/visible/export) still work while held.
    assert_eq!(
        store.get(&id).unwrap().unwrap().content,
        "held incident note"
    );
    assert!(store.list().unwrap().iter().any(|record| record.id == id));
    assert!(
        store
            .list_visible(&omnicode_memory::ScopeView::new())
            .unwrap()
            .iter()
            .any(|record| record.id == id)
    );
    let exported = store.export_json(200).unwrap();
    assert!(exported.contains("held incident note"));

    // Destructive mutations are rejected with typed errors and no pre-image.
    let error = store.forget(&id, "cleanup", 200).unwrap_err();
    assert!(
        matches!(&error, MemoryError::LegalHold { id: held_id, operation: "forget" } if held_id == &id),
        "{error:?}"
    );
    let error = store.update_content(&id, "changed", 201).unwrap_err();
    assert!(matches!(
        error,
        MemoryError::LegalHold {
            operation: "update",
            ..
        }
    ));
    let error = store.supersede(&id, &successor, 202).unwrap_err();
    assert!(matches!(
        error,
        MemoryError::LegalHold {
            operation: "supersede",
            ..
        }
    ));
    let error = store.delete(&id, "cleanup", 203).unwrap_err();
    assert!(matches!(
        error,
        MemoryError::LegalHold {
            operation: "delete",
            ..
        }
    ));
    assert_eq!(
        store.get(&id).unwrap().unwrap().status,
        MemoryStatus::Active
    );
    assert_eq!(store.history(&id).unwrap().len(), 1);

    // Held records do not expire.
    store.set_legal_hold(&held_ephemeral, true, 105).unwrap();
    let expired = store.expire_due(1_000).unwrap();
    assert!(!expired.contains(&held_ephemeral));
    let still = store.get(&held_ephemeral).unwrap().unwrap();
    assert_eq!(still.status, MemoryStatus::Active);
    assert!(still.legal_hold);

    // Releasing the hold allows forget; the pre-image is kept.
    let released = store.set_legal_hold(&id, false, 300).unwrap();
    assert!(!released.legal_hold);
    let history = store.history(&id).unwrap();
    assert_eq!(history.len(), 2);
    assert!(history[1].record.legal_hold);
    assert_eq!(history[1].reason, "legal hold: released");

    let forgotten = store.forget(&id, "user asked", 301).unwrap();
    assert_eq!(forgotten.status, MemoryStatus::Invalidated);
    assert_eq!(forgotten.updated_at, 301);
    let history = store.history(&id).unwrap();
    assert_eq!(history.len(), 3);
    let pre = history.last().unwrap();
    assert_eq!(pre.reason, "forget: user asked");
    assert_eq!(pre.record.status, MemoryStatus::Active);
    assert_eq!(pre.record.content, "held incident note");
    assert!(!pre.record.legal_hold);
    // Forgetting an already invalidated memory is a no-op.
    store.forget(&id, "again", 302).unwrap();
    assert_eq!(store.history(&id).unwrap().len(), 3);
}

#[test]
fn history_keeps_pre_images_and_caps_at_twenty() {
    let (_dir, mut store) = open_store();
    let id = create(&mut store, "version zero", 1);
    for revision in 1..=25 {
        store
            .update_content(&id, &format!("version {revision}"), 1 + revision)
            .unwrap();
    }
    assert_eq!(store.get(&id).unwrap().unwrap().content, "version 25");
    let history = store.history(&id).unwrap();
    assert_eq!(history.len(), 20);
    assert_eq!(history[0].reason, "update");
    assert_eq!(history[0].record.content, "version 5");
    assert_eq!(history.last().unwrap().record.content, "version 24");

    let removed = store.delete(&id, "test cleanup", 100).unwrap();
    assert_eq!(removed.content, "version 25");
    assert!(store.get(&id).unwrap().is_none());
    let history = store.history(&id).unwrap();
    assert_eq!(history.len(), 20);
    assert_eq!(history.last().unwrap().reason, "delete: test cleanup");
    assert_eq!(history.last().unwrap().record.content, "version 25");
}

#[test]
fn supersede_requires_existing_distinct_successor() {
    let (_dir, mut store) = open_store();
    let older = create(&mut store, "lint runs oxlint", 1);
    let newer = create(&mut store, "lint runs oxlint --type-aware", 2);
    assert!(matches!(
        store.supersede(&older, "mem_missing", 3).unwrap_err(),
        MemoryError::NotFound(_)
    ));
    assert!(matches!(
        store.supersede(&older, &older, 3).unwrap_err(),
        MemoryError::InvalidRecord(_)
    ));
    let superseded = store.supersede(&older, &newer, 4).unwrap();
    assert_eq!(superseded.status, MemoryStatus::Superseded);
    assert_eq!(superseded.superseded_by.as_deref(), Some(newer.as_str()));
    assert_eq!(superseded.updated_at, 4);
    let history = store.history(&older).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].reason, format!("supersede: {newer}"));
    assert_eq!(history[0].record.status, MemoryStatus::Active);
    // Repeating the same supersession is a no-op.
    store.supersede(&older, &newer, 5).unwrap();
    assert_eq!(store.history(&older).unwrap().len(), 1);
    let successor = store.get(&newer).unwrap().unwrap();
    assert_eq!(successor.status, MemoryStatus::Active);
    assert_eq!(successor.superseded_by, None);
}

#[test]
fn usage_expiry_and_pinned_retention() {
    let (_dir, mut store) = open_store();
    let active = store
        .create(
            MemoryDraft::new("active user fact", MemoryScope::Global, Provenance::User),
            1,
        )
        .unwrap()
        .id;
    let used = store.mark_used(&active, 50).unwrap();
    assert_eq!(used.last_used_at, Some(50));
    assert_eq!(used.updated_at, 1);
    assert_eq!(store.mark_used(&active, 60).unwrap().last_used_at, Some(60));

    let invalidated = create(&mut store, "to forget", 2);
    let forgotten = store.forget(&invalidated, "wrong", 3).unwrap();
    assert_eq!(forgotten.status, MemoryStatus::Invalidated);
    let after = store.mark_used(&invalidated, 70).unwrap();
    assert_eq!(after.last_used_at, None);

    let ephemeral = store
        .create(
            MemoryDraft::new("ephemeral user fact", MemoryScope::Global, Provenance::User)
                .with_retention(Retention::Ephemeral)
                .with_expires_at(Some(100)),
            10,
        )
        .unwrap()
        .id;
    let persistent = store
        .create(
            MemoryDraft::new("persistent fact", MemoryScope::Global, Provenance::User),
            11,
        )
        .unwrap()
        .id;
    let pinned = store
        .create(
            MemoryDraft::new("pinned fact", MemoryScope::Global, Provenance::User)
                .with_retention(Retention::Pinned)
                .with_expires_at(Some(100)),
            12,
        )
        .unwrap()
        .id;

    let expired = store.expire_due(100).unwrap();
    assert_eq!(expired, vec![ephemeral.clone()]);
    let expired_record = store.get(&ephemeral).unwrap().unwrap();
    assert_eq!(expired_record.status, MemoryStatus::Expired);
    assert!(!expired_record.can_inject(100));
    let history = store.history(&ephemeral).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].reason, "expire");
    assert_eq!(history[0].record.status, MemoryStatus::Active);
    // Already expired records are not expired twice; persistent stays active.
    assert!(store.expire_due(1_000).unwrap().is_empty());
    assert_eq!(
        store.get(&persistent).unwrap().unwrap().status,
        MemoryStatus::Active
    );
    let pinned_record = store.get(&pinned).unwrap().unwrap();
    assert_eq!(pinned_record.status, MemoryStatus::Active);
    assert!(pinned_record.can_inject(1_000));
}
