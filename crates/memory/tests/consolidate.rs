//! Deterministic consolidation tests (spec 0022b): relevance selector,
//! fingerprint normalization and duplicate supersession rules.

use omnicode_memory::{
    MemoryDraft, MemoryScope, MemoryStatus, MemoryStore, Provenance, consolidate_duplicates,
    normalize_for_fingerprint, relevance_score, select_relevant,
};
use tempfile::TempDir;

fn open_store() -> (TempDir, MemoryStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path().join("memory")).unwrap();
    (dir, store)
}

#[test]
fn relevance_selector_is_deterministic_and_ranked() {
    assert_eq!(
        relevance_score("caching sqlite", "sqlite caching strategy"),
        1.0
    );
    assert!((relevance_score("caching sqlite", "caching only") - 0.5).abs() < f64::EPSILON);
    assert_eq!(relevance_score("caching", "unrelated text"), 0.0);
    assert_eq!(relevance_score("the and of", "anything"), 0.0);
    assert_eq!(
        normalize_for_fingerprint("  The  Cache   Uses SQLite "),
        "the cache uses sqlite"
    );
    let items = vec![
        ("low", "caching notes"),
        ("best", "caching sqlite strategy"),
        ("tie-a", "caching sqlite"),
        ("tie-b", "caching sqlite"),
        ("noise", "cooking"),
    ];
    let selected = select_relevant(
        "caching sqlite",
        items.clone(),
        |(_, text)| text.to_string(),
        0.5,
        3,
    );
    let names: Vec<&str> = selected.iter().map(|entry| entry.item.0).collect();
    assert_eq!(names, vec!["best", "tie-a", "tie-b"]);
    assert!(selected[0].score >= selected[1].score);
    let again = select_relevant(
        "caching sqlite",
        items,
        |(_, text)| text.to_string(),
        0.5,
        3,
    );
    assert_eq!(
        names,
        again.iter().map(|entry| entry.item.0).collect::<Vec<_>>()
    );
}

#[test]
fn consolidate_duplicates_keeps_highest_trust_and_supersedes_rest() {
    let (_dir, mut store) = open_store();
    let agent = store
        .create(
            MemoryDraft::new(
                "The cache   uses sqlite",
                MemoryScope::Global,
                Provenance::Agent,
            ),
            1,
        )
        .unwrap();
    let user = store
        .create(
            MemoryDraft::new(
                "the cache uses sqlite",
                MemoryScope::Global,
                Provenance::User,
            ),
            10,
        )
        .unwrap();
    let other_scope = store
        .create(
            MemoryDraft::new(
                "the cache uses sqlite",
                MemoryScope::Repository {
                    repository_id: "repo-a".into(),
                },
                Provenance::Agent,
            ),
            11,
        )
        .unwrap();

    let report = consolidate_duplicates(&mut store, 100).unwrap();
    assert_eq!(report.groups_scanned, 1);
    assert_eq!(report.superseded, vec![(agent.id.clone(), user.id.clone())]);
    assert!(report.skipped_held.is_empty());
    let old = store.get(&agent.id).unwrap().unwrap();
    assert_eq!(old.status, MemoryStatus::Superseded);
    assert_eq!(old.superseded_by.as_deref(), Some(user.id.as_str()));
    let kept = store.get(&user.id).unwrap().unwrap();
    assert_eq!(kept.status, MemoryStatus::Active);
    let scoped = store.get(&other_scope.id).unwrap().unwrap();
    assert_eq!(scoped.status, MemoryStatus::Active);

    // Second pass is a no-op.
    let again = consolidate_duplicates(&mut store, 101).unwrap();
    assert!(again.superseded.is_empty());
    assert_eq!(again.groups_scanned, 0);
}

#[test]
fn consolidate_duplicates_tie_breaks_by_updated_at_then_id() {
    let (_dir, mut store) = open_store();
    let older = store
        .create(
            MemoryDraft::new("same fact", MemoryScope::Global, Provenance::User),
            1,
        )
        .unwrap();
    let newer = store
        .create(
            MemoryDraft::new("same fact", MemoryScope::Global, Provenance::User),
            5,
        )
        .unwrap();
    let report = consolidate_duplicates(&mut store, 100).unwrap();
    assert_eq!(
        report.superseded,
        vec![(older.id.clone(), newer.id.clone())]
    );
}

#[test]
fn consolidate_duplicates_skips_legal_hold_then_resumes_after_release() {
    let (_dir, mut store) = open_store();
    let held = store
        .create(
            MemoryDraft::new("held duplicate", MemoryScope::Global, Provenance::User),
            1,
        )
        .unwrap();
    store.set_legal_hold(&held.id, true, 2).unwrap();
    let active = store
        .create(
            MemoryDraft::new("held duplicate", MemoryScope::Global, Provenance::User),
            5,
        )
        .unwrap();
    let report = consolidate_duplicates(&mut store, 100).unwrap();
    assert!(report.superseded.is_empty());
    assert_eq!(report.skipped_held, vec![held.id.clone()]);
    assert_eq!(
        store.get(&held.id).unwrap().unwrap().status,
        MemoryStatus::Active
    );
    // The non-held duplicate is the canonical successor and stays active.
    assert_eq!(
        store.get(&active.id).unwrap().unwrap().status,
        MemoryStatus::Active
    );

    store.set_legal_hold(&held.id, false, 150).unwrap();
    let report = consolidate_duplicates(&mut store, 200).unwrap();
    // Releasing the hold bumps the held record's timestamp, making it the
    // canonical successor; the other active duplicate is superseded.
    assert_eq!(
        report.superseded,
        vec![(active.id.clone(), held.id.clone())]
    );
    assert!(report.skipped_held.is_empty());
    assert_eq!(
        store.get(&held.id).unwrap().unwrap().status,
        MemoryStatus::Active
    );
}
