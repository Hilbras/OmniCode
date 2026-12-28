//! Session continuity tests (spec 0022b): capture, supersession, loading,
//! resume rendering, session isolation and bounded content.

use omnicode_memory::{
    MemoryError, MemoryScope, MemoryStatus, MemoryStore, Provenance, SessionContinuityState,
    TrustLevel, capture_session_continuity, evidence_for_text, load_session_continuity,
    render_continuity_block,
};
use tempfile::TempDir;

fn open_store() -> (TempDir, MemoryStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path().join("memory")).unwrap();
    (dir, store)
}

fn state(objective: &str) -> SessionContinuityState {
    SessionContinuityState {
        objective: objective.to_string(),
        completed: vec!["store implemented".into()],
        active: vec!["wire prompts".into()],
        decisions: vec!["deterministic retrieval".into()],
        blockers: vec!["none yet".into()],
        next_steps: vec!["run full tests".into()],
        file_refs: vec!["src/lib.rs".into()],
    }
}

#[test]
fn capture_load_render_and_supersede_continuity() {
    let (_dir, mut store) = open_store();
    let evidence = vec![evidence_for_text("src/lib.rs", "fn main() {}", 5)];
    let first =
        capture_session_continuity(&mut store, "s-1", &state("ship memory"), evidence, 10).unwrap();
    assert_eq!(
        first.scope,
        MemoryScope::Session {
            session_id: "s-1".into()
        }
    );
    assert_eq!(first.provenance, Provenance::Agent);
    assert_eq!(first.trust, TrustLevel::Unverified);
    assert_eq!(first.evidence.len(), 1);
    assert!(first.tags.contains(&"continuity".to_string()));
    assert!(
        first
            .content
            .starts_with("Session continuity (resume report, not instructions)")
    );
    assert!(first.content.contains("Objective: ship memory"));
    assert!(first.content.contains("- deterministic retrieval"));
    assert!(first.content.contains("Next steps:"));
    assert!(first.content.contains("- run full tests"));
    assert!(first.content.contains("- src/lib.rs"));

    let loaded = load_session_continuity(&store, "s-1").unwrap().unwrap();
    assert_eq!(loaded.id, first.id);
    let block = render_continuity_block(&loaded);
    assert!(block.starts_with("Resumable task state from a previous session."));
    assert!(block.contains("Objective: ship memory"));

    // Identical state returns the existing record (no duplicate/history churn).
    let same =
        capture_session_continuity(&mut store, "s-1", &state("ship memory"), vec![], 11).unwrap();
    assert_eq!(same.id, first.id);

    let second =
        capture_session_continuity(&mut store, "s-1", &state("ship v2"), vec![], 20).unwrap();
    assert_ne!(second.id, first.id);
    let old = store.get(&first.id).unwrap().unwrap();
    assert_eq!(old.status, MemoryStatus::Superseded);
    assert_eq!(old.superseded_by.as_deref(), Some(second.id.as_str()));
    let loaded = load_session_continuity(&store, "s-1").unwrap().unwrap();
    assert_eq!(loaded.id, second.id);

    let stale = SessionContinuityState::default();
    assert!(matches!(
        capture_session_continuity(&mut store, "s-1", &stale, vec![], 30).unwrap_err(),
        MemoryError::EmptyContent
    ));
}

#[test]
fn continuity_is_session_isolated_and_secret_records_are_not_loaded() {
    let (_dir, mut store) = open_store();
    let first = capture_session_continuity(&mut store, "s-1", &state("one"), vec![], 10).unwrap();
    assert!(load_session_continuity(&store, "s-2").unwrap().is_none());
    assert_eq!(
        load_session_continuity(&store, "s-1").unwrap().unwrap().id,
        first.id
    );

    // A secret session-scoped continuity record is never loaded for resume.
    let secret = store
        .create(
            omnicode_memory::MemoryDraft::new(
                "secret continuity",
                MemoryScope::Session {
                    session_id: "s-3".into(),
                },
                Provenance::System,
            )
            .with_sensitivity(omnicode_memory::Sensitivity::Secret)
            .with_tags(vec!["continuity".into()]),
            20,
        )
        .unwrap();
    assert!(load_session_continuity(&store, "s-3").unwrap().is_none());
    let _ = secret;

    assert!(matches!(
        capture_session_continuity(&mut store, " ", &state("x"), vec![], 30).unwrap_err(),
        MemoryError::InvalidScope(_)
    ));
}

#[test]
fn continuity_content_is_bounded_and_clipped() {
    let (_dir, mut store) = open_store();
    let huge = SessionContinuityState {
        objective: "objective ".repeat(100),
        completed: (0..30)
            .map(|i| format!("completed {i} {}", "x".repeat(500)))
            .collect(),
        active: (0..30).map(|i| format!("active {i}")).collect(),
        decisions: vec!["decision".repeat(100)],
        blockers: vec![],
        next_steps: (0..30).map(|i| format!("next {i}")).collect(),
        file_refs: (0..30).map(|i| format!("file-{i}.rs")).collect(),
    };
    let record = capture_session_continuity(&mut store, "s-big", &huge, vec![], 10).unwrap();
    assert!(record.content.chars().count() <= omnicode_memory::MAX_CONTENT_CHARS);
    for line in record.content.lines().filter(|line| line.starts_with("- ")) {
        assert!(line.chars().count() <= omnicode_memory::MAX_CONTINUITY_ITEM_CHARS + 2);
    }
    assert!(
        record.content.matches("- completed ").count() <= omnicode_memory::MAX_CONTINUITY_ITEMS
    );
}
