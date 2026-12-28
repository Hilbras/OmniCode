//! SDK memory port/control integration tests (spec 0022c): tools port CRUD,
//! trust/secret gates, events, curated live state, review queue and export.

use std::fs;

use omnicode_config::Config;
use omnicode_memory::{MemoryStore, Sensitivity, TrustLevel};
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::memory_control;
use omnicode_sdk::memory_runtime;
use omnicode_sdk::tools::memory_port::{
    MemoryForgetRequest, MemoryManageRequest, MemorySaveRequest, MemorySearchRequest,
};
use omnicode_sdk::{Harness, SessionHandle};

fn setup() -> (
    tempfile::TempDir,
    std::path::PathBuf,
    std::path::PathBuf,
    SessionHandle,
) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("memory tools").unwrap();
    (dir, home, work, handle)
}

fn events_with_action(handle: &SessionHandle, action: &str) -> usize {
    handle
        .events()
        .unwrap()
        .into_iter()
        .filter(|event| event.kind == "memory_updated" && event.payload["action"] == action)
        .count()
}

#[test]
fn memory_port_save_search_gates_events_and_control_operations() {
    let (_dir, home, work, handle) = setup();
    let config = Config::default();
    let port = memory_runtime::memory_port(&handle, &config, &work).expect("memory enabled");

    let saved = port
        .save(MemorySaveRequest {
            content: "project caching uses sqlite".into(),
            scope: Some("repository".into()),
            tags: vec!["architecture".into()],
            evidence_paths: vec![],
            sensitivity: None,
            review: false,
        })
        .unwrap();
    assert!(!saved.queued);
    let record = saved.record.expect("saved record");
    assert_eq!(record.trust, "unverified");
    assert_eq!(record.provenance, "agent");
    assert_eq!(record.scope, "repository");
    assert_eq!(record.sensitivity, "normal");
    assert_eq!(record.tags, vec!["architecture"]);
    assert_eq!(events_with_action(&handle, "saved"), 1);
    assert_eq!(
        handle
            .events()
            .unwrap()
            .iter()
            .find(|event| event.kind == "memory_updated")
            .unwrap()
            .payload["id"],
        record.id
    );

    // Explicit search includes unverified by default; trusted-only excludes it.
    let hits = port
        .search(MemorySearchRequest {
            query: "caching sqlite".into(),
            scope: None,
            include_untrusted: true,
            limit: None,
        })
        .unwrap();
    assert_eq!(hits.hits.len(), 1);
    assert_eq!(hits.hits[0].record.id, record.id);
    assert!(hits.complete);
    let trusted_only = port
        .search(MemorySearchRequest {
            query: "caching sqlite".into(),
            scope: None,
            include_untrusted: false,
            limit: None,
        })
        .unwrap();
    assert!(trusted_only.hits.is_empty());
    let filtered = port
        .search(MemorySearchRequest {
            query: "caching sqlite".into(),
            scope: Some("global".into()),
            include_untrusted: true,
            limit: None,
        })
        .unwrap();
    assert!(filtered.hits.is_empty());

    // Secret saves never appear in search, even explicit/untrusted.
    let secret = port
        .save(MemorySaveRequest {
            content: "caching secret credential".into(),
            scope: Some("repository".into()),
            tags: vec![],
            evidence_paths: vec![],
            sensitivity: Some("secret".into()),
            review: false,
        })
        .unwrap()
        .record
        .unwrap();
    assert_eq!(secret.sensitivity, "secret");
    let hidden = port
        .search(MemorySearchRequest {
            query: "caching secret credential".into(),
            scope: None,
            include_untrusted: true,
            limit: None,
        })
        .unwrap();
    assert!(!hidden.hits.iter().any(|hit| hit.record.id == secret.id));
    // Model-facing manage list/show also never expose secret content.
    let listed = port
        .manage(MemoryManageRequest {
            action: "list".into(),
            id: None,
            scope: None,
            status: Some("all".into()),
            limit: None,
        })
        .unwrap();
    assert!(!listed.records.iter().any(|record| record.id == secret.id));
    let secret_show = port
        .manage(MemoryManageRequest {
            action: "show".into(),
            id: Some(secret.id.clone()),
            scope: None,
            status: None,
            limit: None,
        })
        .unwrap_err();
    assert!(secret_show.contains("secret"), "{secret_show}");

    // User confirmation (control API, user-only path) promotes trust.
    let confirmed =
        memory_control::confirm_memory(&config, &home, &work, Some(&handle.id()), &record.id, 100)
            .unwrap();
    assert!(matches!(
        confirmed,
        memory_control::MemoryConfirmOutcome::Confirmed(_)
    ));
    assert_eq!(events_with_action(&handle, "confirmed"), 1);
    let now_trusted = port
        .search(MemorySearchRequest {
            query: "caching sqlite".into(),
            scope: None,
            include_untrusted: false,
            limit: None,
        })
        .unwrap();
    assert_eq!(now_trusted.hits.len(), 1);

    // Duplicate saves + consolidate through manage.
    let duplicate = port
        .save(MemorySaveRequest {
            content: "project caching uses sqlite".into(),
            scope: Some("repository".into()),
            tags: vec![],
            evidence_paths: vec![],
            sensitivity: None,
            review: false,
        })
        .unwrap()
        .record
        .unwrap();
    let report = port
        .manage(MemoryManageRequest {
            action: "consolidate".into(),
            id: None,
            scope: None,
            status: None,
            limit: None,
        })
        .unwrap();
    assert!(
        report.affected_ids.contains(&duplicate.id),
        "{:?}",
        report.affected_ids
    );
    assert!(events_with_action(&handle, "superseded") >= 1);

    // Forget through the port invalidates and emits.
    let forgotten = port
        .forget(MemoryForgetRequest {
            id: record.id.clone(),
            reason: Some("outdated".into()),
        })
        .unwrap();
    assert_eq!(forgotten.status, "invalidated");
    assert_eq!(events_with_action(&handle, "forgotten"), 1);
    let store = MemoryStore::open_home(&home).unwrap();
    assert_eq!(
        store.get(&record.id).unwrap().unwrap().status.as_str(),
        "invalidated"
    );
    assert_eq!(
        store.get(&secret.id).unwrap().unwrap().sensitivity,
        Sensitivity::Secret
    );
    assert_eq!(
        store.get(&record.id).unwrap().unwrap().trust,
        TrustLevel::Trusted
    );
}
