//! Lexical retrieval tests (spec 0022b): ranking, stems/synonyms, scope and
//! trust/secret gates, honest budget reporting and usage tracking.

use omnicode_memory::{
    MemoryDraft, MemoryScope, MemoryStore, Provenance, Retention, RetrievalQuery, ScopeView,
    Sensitivity, index_terms, render_retrieved_block, retrieve, stem, tokenize,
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
fn tokenization_stemming_and_synonyms_are_identifier_aware() {
    assert_eq!(
        tokenize("parseJSON HTTPServer"),
        vec!["parse", "json", "http", "server"]
    );
    assert_eq!(tokenize("snake_case-kebab"), vec!["snake", "case", "kebab"]);
    assert_eq!(stem("writes"), "write");
    assert_eq!(stem("processes"), "process");
    assert_eq!(stem("repositories"), "repository");
    assert_eq!(stem("linting"), "lint");
    assert_eq!(stem("linter"), "lint");
    assert_eq!(stem("is"), "is");
    assert_eq!(stem("version"), "version");
    for synonym in ["repo", "repositories", "repository"] {
        let terms = index_terms(synonym);
        assert!(terms.contains(&"repo".to_string()), "{terms:?}");
        assert!(terms.contains(&"repository".to_string()), "{terms:?}");
    }
    assert!(index_terms("database").contains(&"db".to_string()));
}

#[test]
fn ranking_prefers_relevant_records_with_synonyms_and_stems() {
    let (_dir, mut store) = open_store();
    let repo = create(
        &mut store,
        "the repository uses sqlite for caching",
        MemoryScope::Global,
        Provenance::User,
        1,
    );
    let _unrelated = create(
        &mut store,
        "cooking recipes for weekend pasta",
        MemoryScope::Global,
        Provenance::User,
        2,
    );
    let camel = create(
        &mut store,
        "parseJSON normalizes HTTPServer responses",
        MemoryScope::Global,
        Provenance::User,
        3,
    );
    let db = create(
        &mut store,
        "the database schema is migrated by sqlx",
        MemoryScope::Global,
        Provenance::User,
        4,
    );
    let lint = create(
        &mut store,
        "the linter checks formatting before commit",
        MemoryScope::Global,
        Provenance::User,
        5,
    );

    let result = retrieve(
        &store,
        &RetrievalQuery::explicit("repo caching", view("s-1"), 100),
    )
    .unwrap();
    assert_eq!(result.results.len(), 1, "{:?}", result.results);
    assert_eq!(result.results[0].record.id, repo);
    assert!(result.complete);
    assert!(result.reason.is_none());

    let camel_result = retrieve(
        &store,
        &RetrievalQuery::explicit("parseJSON responses", view("s-1"), 100),
    )
    .unwrap();
    assert_eq!(camel_result.results[0].record.id, camel);
    let http_result = retrieve(
        &store,
        &RetrievalQuery::explicit("http server", view("s-1"), 100),
    )
    .unwrap();
    assert_eq!(http_result.results[0].record.id, camel);

    let db_result = retrieve(
        &store,
        &RetrievalQuery::explicit("db schema", view("s-1"), 100),
    )
    .unwrap();
    assert_eq!(db_result.results[0].record.id, db);

    let lint_result = retrieve(
        &store,
        &RetrievalQuery::explicit("linting", view("s-1"), 100),
    )
    .unwrap();
    assert_eq!(lint_result.results[0].record.id, lint);
    assert!(lint_result.results[0].score > 0.0);
}

#[test]
fn auto_injection_gates_and_scope_isolation() {
    let (_dir, mut store) = open_store();
    let unverified = create(
        &mut store,
        "caching uses memory records",
        MemoryScope::Global,
        Provenance::Agent,
        1,
    );
    let trusted = create(
        &mut store,
        "caching uses sqlite",
        MemoryScope::Global,
        Provenance::User,
        2,
    );
    let secret = store
        .create(
            MemoryDraft::new(
                "caching secret token abc123",
                MemoryScope::Global,
                Provenance::System,
            )
            .with_sensitivity(Sensitivity::Secret),
            3,
        )
        .unwrap()
        .id;
    let held = create(
        &mut store,
        "caching held incident note",
        MemoryScope::Global,
        Provenance::User,
        4,
    );
    store.set_legal_hold(&held, true, 4).unwrap();
    let expired = store
        .create(
            MemoryDraft::new(
                "caching expired note",
                MemoryScope::Global,
                Provenance::User,
            )
            .with_retention(Retention::Ephemeral)
            .with_expires_at(Some(50)),
            5,
        )
        .unwrap()
        .id;
    let old = create(
        &mut store,
        "caching old value",
        MemoryScope::Global,
        Provenance::User,
        6,
    );
    let successor = create(
        &mut store,
        "caching new value",
        MemoryScope::Global,
        Provenance::User,
        7,
    );
    store.supersede(&old, &successor, 8).unwrap();
    let repo_a = create(
        &mut store,
        "caching repo a strategy",
        MemoryScope::Repository {
            repository_id: "repo".into(),
        },
        Provenance::User,
        9,
    );
    let repo_b = create(
        &mut store,
        "caching repo b strategy",
        MemoryScope::Repository {
            repository_id: "other-repo".into(),
        },
        Provenance::User,
        10,
    );
    let session_only = create(
        &mut store,
        "caching session scoped note",
        MemoryScope::Session {
            session_id: "s-1".into(),
        },
        Provenance::User,
        11,
    );

    let auto = retrieve(
        &store,
        &RetrievalQuery::auto_inject("caching", view("s-1"), 100),
    )
    .unwrap();
    let auto_ids: Vec<&str> = auto
        .results
        .iter()
        .map(|item| item.record.id.as_str())
        .collect();
    assert!(auto.complete, "{:?}", auto.reason);
    for id in [&trusted, &successor, &repo_a, &session_only] {
        assert!(
            auto_ids.contains(&id.as_str()),
            "auto missing {id}: {auto_ids:?}"
        );
    }
    for id in [&unverified, &secret, &held, &expired, &old, &repo_b] {
        assert!(
            !auto_ids.contains(&id.as_str()),
            "auto leaked {id}: {auto_ids:?}"
        );
    }

    // Explicit search includes unverified with an explicit label, never secret.
    let explicit = retrieve(
        &store,
        &RetrievalQuery::explicit("caching", view("s-1"), 100),
    )
    .unwrap();
    let ids: Vec<&str> = explicit
        .results
        .iter()
        .map(|item| item.record.id.as_str())
        .collect();
    assert!(ids.contains(&unverified.as_str()));
    assert!(!ids.contains(&secret.as_str()));
    let block = render_retrieved_block(&explicit);
    assert!(block.contains("[unverified/global]"), "{block}");
    assert!(block.contains("caching uses memory records"), "{block}");
    assert!(!block.contains("abc123"), "{block}");

    // Explicit can exclude unverified or include held.
    let trusted_only = retrieve(
        &store,
        &RetrievalQuery::explicit("caching", view("s-1"), 100).with_include_unverified(false),
    )
    .unwrap();
    assert!(
        !trusted_only
            .results
            .iter()
            .any(|item| item.record.id == unverified)
    );
    let with_held = retrieve(
        &store,
        &RetrievalQuery::explicit("caching", view("s-1"), 100).with_include_held(true),
    )
    .unwrap();
    assert!(with_held.results.iter().any(|item| item.record.id == held));

    // Another session sees its own session scope only.
    let other = retrieve(
        &store,
        &RetrievalQuery::auto_inject("caching", view("s-2"), 100),
    )
    .unwrap();
    assert!(
        !other
            .results
            .iter()
            .any(|item| item.record.id == session_only)
    );
}
