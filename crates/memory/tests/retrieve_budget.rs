//! Retrieval budget honesty, deterministic ordering, usage tracking and
//! workspace/channel scope filters (spec 0022b).

use omnicode_memory::{
    MemoryDraft, MemoryScope, MemoryStore, Provenance, Retention, RetrievalBudget, RetrievalQuery,
    ScopeView, note_access, render_retrieved_block, retrieve,
};
use tempfile::TempDir;

fn open_store() -> (TempDir, MemoryStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path().join("memory")).unwrap();
    (dir, store)
}

fn view(session: &str) -> ScopeView {
    ScopeView::new()
        .with_workspace("ws")
        .with_repository("repo")
        .with_session(session)
}

fn create(
    store: &mut MemoryStore,
    content: &str,
    scope: MemoryScope,
    provenance: Provenance,
    now: i64,
) -> String {
    store
        .create(MemoryDraft::new(content, scope, provenance), now)
        .unwrap()
        .id
}

#[test]
fn budget_limits_are_honest_and_report_constraints() {
    let (_dir, mut store) = open_store();
    for index in 0..5 {
        create(
            &mut store,
            &format!(
                "caching strategy number {index} with many additional detail words for clipping"
            ),
            MemoryScope::Global,
            Provenance::User,
            index,
        );
    }
    let query = RetrievalQuery::explicit("caching", view("s-1"), 100);
    let all = retrieve(&store, &query).unwrap();
    assert_eq!(all.results.len(), 5);
    assert!(all.complete);
    assert!(all.reason.is_none());

    let limited = retrieve(
        &store,
        &query.clone().with_budget(RetrievalBudget {
            max_results: 2,
            max_context_chars: 10_000,
            max_memory_chars: 600,
            max_candidates: 400,
            max_bytes: None,
        }),
    )
    .unwrap();
    assert_eq!(limited.results.len(), 2);
    assert!(!limited.complete);
    assert!(limited.reason.as_deref().unwrap().contains("max_results"));
    assert_eq!(limited.budget.dropped_by_budget, 3);
    assert!(limited.budget.truncated);

    let context = retrieve(
        &store,
        &query.clone().with_budget(RetrievalBudget {
            max_results: 8,
            max_context_chars: 64,
            max_memory_chars: 60,
            max_candidates: 400,
            max_bytes: None,
        }),
    )
    .unwrap();
    assert_eq!(context.results.len(), 1, "{:?}", context.results);
    assert!(!context.complete);
    let reason = context.reason.as_deref().unwrap();
    assert!(reason.contains("max_memory_chars"), "{reason}");
    assert!(reason.contains("max_context_chars"), "{reason}");

    let candidates = retrieve(
        &store,
        &query.clone().with_budget(RetrievalBudget {
            max_results: 8,
            max_context_chars: 10_000,
            max_memory_chars: 600,
            max_candidates: 2,
            max_bytes: None,
        }),
    )
    .unwrap();
    assert!(!candidates.complete);
    assert!(
        candidates
            .reason
            .as_deref()
            .unwrap()
            .contains("max_candidates")
    );
    assert!(candidates.results.len() <= 2);

    // Query > 512 chars is truncated honestly.
    let long_query = format!("caching {}", "word ".repeat(200));
    let truncated = retrieve(
        &store,
        &RetrievalQuery::explicit(long_query, view("s-1"), 100),
    )
    .unwrap();
    assert!(!truncated.complete);
    assert!(
        truncated
            .reason
            .as_deref()
            .unwrap()
            .contains("query_truncated")
    );
    assert!(truncated.normalized_query.chars().count() <= 512);
}

#[test]
fn no_match_and_stopword_queries_are_complete_and_empty() {
    let (_dir, mut store) = open_store();
    create(
        &mut store,
        "the caching layer uses sqlite",
        MemoryScope::Global,
        Provenance::User,
        1,
    );
    let none = retrieve(
        &store,
        &RetrievalQuery::explicit("quantum entanglement", view("s-1"), 100),
    )
    .unwrap();
    assert!(none.results.is_empty());
    assert!(none.complete);
    assert!(none.reason.is_none());
    assert!(render_retrieved_block(&none).is_empty());

    let stop = retrieve(
        &store,
        &RetrievalQuery::explicit("the and of", view("s-1"), 100),
    )
    .unwrap();
    assert!(stop.results.is_empty());
    assert!(stop.complete);
}

#[test]
fn ranking_is_deterministic_and_usage_is_tracked() {
    let (_dir, mut store) = open_store();
    let first = create(
        &mut store,
        "caching alpha note",
        MemoryScope::Global,
        Provenance::User,
        5,
    );
    let second = create(
        &mut store,
        "caching beta note",
        MemoryScope::Global,
        Provenance::User,
        5,
    );
    let query = RetrievalQuery::auto_inject("caching", view("s-1"), 100);
    let one = retrieve(&store, &query).unwrap();
    let two = retrieve(&store, &query).unwrap();
    assert_eq!(one, two);
    let ids: Vec<&str> = one
        .results
        .iter()
        .map(|item| item.record.id.as_str())
        .collect();
    assert_eq!(ids, vec![first.as_str(), second.as_str()]);
    assert_eq!(note_access(&mut store, &one, 500).unwrap(), 2);
    assert_eq!(store.get(&first).unwrap().unwrap().last_used_at, Some(500));
    assert_eq!(store.get(&second).unwrap().unwrap().last_used_at, Some(500));

    // Retention tracking: ephemeral expiry still works through the store.
    let ephemeral = store
        .create(
            MemoryDraft::new("caching ephemeral", MemoryScope::Global, Provenance::User)
                .with_retention(Retention::Ephemeral)
                .with_expires_at(Some(600)),
            10,
        )
        .unwrap();
    assert_eq!(store.expire_due(600).unwrap(), vec![ephemeral.id.clone()]);
    let after = retrieve(&store, &query).unwrap();
    assert!(
        !after
            .results
            .iter()
            .any(|item| item.record.id == ephemeral.id)
    );
}

#[test]
fn pinned_records_rank_above_identical_unpinned_scores() {
    let (_dir, mut store) = open_store();
    let regular = create(
        &mut store,
        "caching strategy uses sqlite",
        MemoryScope::Global,
        Provenance::User,
        5,
    );
    let pinned = store
        .create(
            MemoryDraft::new(
                "caching strategy uses sqlite",
                MemoryScope::Global,
                Provenance::User,
            )
            .with_retention(Retention::Pinned),
            5,
        )
        .unwrap()
        .id;
    let result = retrieve(
        &store,
        &RetrievalQuery::explicit("caching strategy sqlite", view("s-1"), 100),
    )
    .unwrap();
    let ids: Vec<&str> = result
        .results
        .iter()
        .map(|item| item.record.id.as_str())
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&regular.as_str()) && ids.contains(&pinned.as_str()));
    assert_eq!(ids[0], pinned, "pinned record should rank first: {ids:?}");
}

#[test]
fn explicit_workspace_and_channel_scope_filters() {
    let (_dir, mut store) = open_store();
    let channel = create(
        &mut store,
        "caching channel guidance",
        MemoryScope::Channel {
            channel_id: "chan-1".into(),
        },
        Provenance::User,
        1,
    );
    let workspace = create(
        &mut store,
        "caching workspace guidance",
        MemoryScope::Workspace {
            workspace_id: "ws".into(),
        },
        Provenance::User,
        2,
    );
    let in_channel = ScopeView::new().with_workspace("ws").with_channel("chan-1");
    let result = retrieve(
        &store,
        &RetrievalQuery::explicit("caching", in_channel.clone(), 100),
    )
    .unwrap();
    let ids: Vec<&str> = result
        .results
        .iter()
        .map(|item| item.record.id.as_str())
        .collect();
    assert!(ids.contains(&channel.as_str()));
    assert!(ids.contains(&workspace.as_str()));
    let wrong_workspace = ScopeView::new()
        .with_workspace("other")
        .with_channel("chan-1");
    let result = retrieve(
        &store,
        &RetrievalQuery::explicit("caching", wrong_workspace, 100),
    )
    .unwrap();
    assert!(result.results.iter().any(|item| item.record.id == channel));
    assert!(
        !result
            .results
            .iter()
            .any(|item| item.record.id == workspace)
    );
}
