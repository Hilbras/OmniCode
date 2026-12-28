//! Capture tests (spec 0022b): preference extraction/trust, agent saves,
//! file evidence, compaction task-state capture and the review queue.

use std::fs;

use omnicode_memory::{
    MemoryDraft, MemoryScope, MemoryStatus, MemoryStore, Provenance, ReviewQueue, TrustActor,
    TrustLevel, capture_agent, capture_compaction_task_state, capture_user_preferences,
    collect_file_evidence, extract_preferences, load_session_continuity, parse_compaction_summary,
};
use tempfile::TempDir;

fn open_store() -> (TempDir, MemoryStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path().join("memory")).unwrap();
    (dir, store)
}

#[test]
fn extract_preferences_is_deterministic_and_preserves_negation() {
    let text = "I prefer pnpm over npm. Always run cargo fmt before committing! \
                I don't like tabs; Going forward, use spaces. \
                I PREFER PNPM OVER NPM. What do you always do?";
    let prefs = extract_preferences(text);
    assert_eq!(
        prefs,
        vec![
            "I prefer pnpm over npm".to_string(),
            "Always run cargo fmt before committing".to_string(),
            "I don't like tabs".to_string(),
            "Going forward, use spaces".to_string(),
        ]
    );
    assert!(extract_preferences("The build is slow today.").is_empty());
    assert!(extract_preferences("Do you always cache this?").is_empty());
    assert_eq!(
        extract_preferences("I prefer pnpm.  I prefer pnpm!"),
        vec!["I prefer pnpm".to_string()]
    );
}

#[test]
fn capture_user_preferences_is_trusted_and_dedupes() {
    let (_dir, mut store) = open_store();
    let created = capture_user_preferences(
        &mut store,
        "I prefer pnpm over npm. Always run cargo fmt before committing.",
        MemoryScope::Global,
        100,
    )
    .unwrap();
    assert_eq!(created.len(), 2);
    for record in &created {
        assert_eq!(record.provenance, Provenance::User);
        assert_eq!(record.trust, TrustLevel::Trusted);
        assert_eq!(record.tags, vec!["preference"]);
        assert_eq!(record.scope_key, "global");
        assert!(record.can_inject(100));
    }
    let again = capture_user_preferences(
        &mut store,
        "I prefer pnpm over npm.",
        MemoryScope::Global,
        101,
    )
    .unwrap();
    assert!(again.is_empty());
    // Same statement in another scope is a distinct memory.
    let repo = capture_user_preferences(
        &mut store,
        "I prefer pnpm over npm.",
        MemoryScope::Repository {
            repository_id: "repo-a".into(),
        },
        102,
    )
    .unwrap();
    assert_eq!(repo.len(), 1);
    assert_eq!(repo[0].scope_key, "repository:repo-a");
}

#[test]
fn capture_agent_starts_unverified_and_file_evidence_is_collected() {
    let (dir, mut store) = open_store();
    let root = dir.path();
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::write(root.join("docs/plan.md"), "ship friday").unwrap();
    let absolute = root.join("docs/plan.md").to_string_lossy().into_owned();
    let evidence = collect_file_evidence(
        root,
        &[
            "docs/plan.md".to_string(),
            "missing.md".to_string(),
            absolute.clone(),
            absolute,
        ],
        50,
    );
    assert_eq!(evidence.len(), 1);
    assert_eq!(evidence[0].path, "docs/plan.md");
    assert!(evidence[0].hash.starts_with("blake3:"));
    assert_eq!(evidence[0].captured_at, 50);

    let record = capture_agent(
        &mut store,
        "  we ship on fridays  ",
        MemoryScope::Global,
        vec!["release".into()],
        evidence,
        100,
    )
    .unwrap();
    assert_eq!(record.content, "we ship on fridays");
    assert_eq!(record.provenance, Provenance::Agent);
    assert_eq!(record.trust, TrustLevel::Unverified);
    assert_eq!(record.tags, vec!["release"]);
    assert_eq!(record.evidence.len(), 1);
    let error = store
        .promote(
            &record.id,
            TrustLevel::Trusted,
            TrustActor::Agent,
            true,
            101,
        )
        .unwrap_err();
    assert!(matches!(
        error,
        omnicode_memory::MemoryError::TrustEscalation(_)
    ));
    let confirmed = store.confirm_by_user(&record.id, 102).unwrap();
    assert_eq!(confirmed.trust, TrustLevel::Trusted);
    let report = store.refresh_evidence(root, 103).unwrap();
    assert_eq!(report.changed, 1);
    assert_eq!(
        store.get(&record.id).unwrap().unwrap().trust,
        TrustLevel::Verified
    );
}

#[test]
fn parse_compaction_summary_reads_fixed_headings() {
    let summary = "\
## Objective
- Ship the memory runtime

## Requirements
- Keep files small

## Decisions
- Use deterministic retrieval
- No model calls for capture

## Work State
### Completed
- Store implemented
### Active
- Wiring prompts
### Blocked
(none)

## Next Move
1. Wire compaction capture
2. Run tests

## Relevant Files
- `crates/memory/src/retrieve.rs`: retrieval
- src/lib.rs: entry
";
    let state = parse_compaction_summary(summary).unwrap();
    assert_eq!(state.objective, "Ship the memory runtime");
    assert_eq!(
        state.decisions,
        vec![
            "Use deterministic retrieval".to_string(),
            "No model calls for capture".to_string()
        ]
    );
    assert_eq!(state.completed, vec!["Store implemented"]);
    assert_eq!(state.active, vec!["Wiring prompts"]);
    assert!(state.blockers.is_empty());
    assert_eq!(
        state.next_steps,
        vec![
            "Wire compaction capture".to_string(),
            "Run tests".to_string()
        ]
    );
    assert_eq!(
        state.file_refs,
        vec![
            "crates/memory/src/retrieve.rs".to_string(),
            "src/lib.rs".to_string()
        ]
    );
    assert!(parse_compaction_summary("just prose with no headings").is_none());
    let only_active = parse_compaction_summary("## Work State\n### Active\n- one item").unwrap();
    assert_eq!(only_active.objective, "Task state captured at compaction");
    assert_eq!(only_active.active, vec!["one item"]);
}

#[test]
fn capture_compaction_task_state_supersedes_and_cites_files() {
    let (dir, mut store) = open_store();
    let root = dir.path();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/lib.rs"), "pub fn go() {}").unwrap();
    let summary_one = "## Objective\n- First objective\n\n## Decisions\n- Use sqlite\n\n## Work State\n### Active\n- step one\n\n## Next Move\n- step two\n\n## Relevant Files\n- `src/lib.rs`: entry";
    let first = capture_compaction_task_state(&mut store, "s-1", summary_one, root, 100)
        .unwrap()
        .expect("task state");
    assert_eq!(
        first.scope,
        MemoryScope::Session {
            session_id: "s-1".into()
        }
    );
    assert!(first.tags.contains(&"continuity".to_string()));
    assert!(first.tags.contains(&"task_state".to_string()));
    assert_eq!(first.trust, TrustLevel::Unverified);
    assert_eq!(first.evidence.len(), 1);
    assert_eq!(first.evidence[0].path, "src/lib.rs");
    assert!(first.content.contains("Objective: First objective"));
    assert!(first.content.contains("- Use sqlite"));
    assert!(first.content.contains("Next steps:"));
    assert!(first.content.contains("- step two"));

    // Identical summary returns the existing record without churn.
    let same = capture_compaction_task_state(&mut store, "s-1", summary_one, root, 101)
        .unwrap()
        .unwrap();
    assert_eq!(same.id, first.id);
    assert_eq!(store.list().unwrap().len(), 1);

    let summary_two = "## Objective\n- Second objective\n\n## Next Move\n- finish";
    let second = capture_compaction_task_state(&mut store, "s-1", summary_two, root, 200)
        .unwrap()
        .unwrap();
    assert_ne!(second.id, first.id);
    let old = store.get(&first.id).unwrap().unwrap();
    assert_eq!(old.status, MemoryStatus::Superseded);
    assert_eq!(old.superseded_by.as_deref(), Some(second.id.as_str()));
    let loaded = load_session_continuity(&store, "s-1").unwrap().unwrap();
    assert_eq!(loaded.id, second.id);
    assert!(loaded.content.contains("Objective: Second objective"));

    assert!(
        capture_compaction_task_state(&mut store, "s-1", "no headings", root, 300)
            .unwrap()
            .is_none()
    );
    let other = capture_compaction_task_state(&mut store, "s-2", summary_two, root, 301)
        .unwrap()
        .unwrap();
    assert_eq!(
        load_session_continuity(&store, "s-2").unwrap().unwrap().id,
        other.id
    );
    assert_eq!(
        load_session_continuity(&store, "s-1").unwrap().unwrap().id,
        second.id
    );
}

#[test]
fn review_queue_dedupes_approves_and_rejects() {
    let (_dir, mut store) = open_store();
    let queue = ReviewQueue::for_store(&store);
    let draft = MemoryDraft::new("queued agent fact", MemoryScope::Global, Provenance::Agent);
    let (first, created) = queue
        .enqueue(draft.clone(), "needs confirmation", 100)
        .unwrap();
    assert!(created);
    assert!(first.id.starts_with("rev_"));
    assert_eq!(first.reason, "needs confirmation");
    let (duplicate, created) = queue
        .enqueue(
            MemoryDraft::new(
                "  queued   agent fact  ",
                MemoryScope::Global,
                Provenance::Agent,
            ),
            "again",
            101,
        )
        .unwrap();
    assert!(!created);
    assert_eq!(duplicate.id, first.id);
    assert_eq!(queue.pending().unwrap().len(), 1);
    let (other_scope, created) = queue
        .enqueue(
            MemoryDraft::new(
                "queued agent fact",
                MemoryScope::Repository {
                    repository_id: "repo".into(),
                },
                Provenance::Agent,
            ),
            "other",
            102,
        )
        .unwrap();
    assert!(created);
    assert_eq!(queue.pending().unwrap().len(), 2);

    let approved = queue.approve(&mut store, &first.id, 200).unwrap();
    assert_eq!(approved.content, "queued agent fact");
    assert_eq!(approved.trust, TrustLevel::Unverified);
    assert_eq!(queue.pending().unwrap().len(), 1);
    assert_eq!(queue.pending().unwrap()[0].id, other_scope.id);
    queue.reject(&other_scope.id).unwrap();
    assert!(queue.pending().unwrap().is_empty());
    assert!(matches!(
        queue.approve(&mut store, "rev_missing", 201).unwrap_err(),
        omnicode_memory::MemoryError::ReviewNotFound(_)
    ));
    let path = queue.dir().join(omnicode_memory::REVIEW_FILE);
    let file: serde_json::Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(file["version"], 1);
    assert!(file["items"].as_array().unwrap().is_empty());
}
