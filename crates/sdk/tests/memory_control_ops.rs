//! SDK memory curated state, review queue, export and config tests (spec 0022c).

use std::fs;

use omnicode_config::Config;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::memory_control;
use omnicode_sdk::memory_runtime;
use omnicode_sdk::tools::memory_port::{CuratedMemoryRequest, MemorySaveRequest};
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
    let handle = harness.create_session("memory control").unwrap();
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
fn curated_memory_tool_state_queue_and_export_work_end_to_end() {
    let (_dir, home, work, handle) = setup();
    let config = Config::default();
    let port = memory_runtime::memory_port(&handle, &config, &work).expect("memory enabled");

    let added = port
        .curated(CuratedMemoryRequest {
            target: "memory".into(),
            action: "add".into(),
            content: Some("the project uses sqlite".into()),
            old_text: None,
            new_text: None,
        })
        .unwrap();
    assert!(added.changed);
    assert_eq!(added.entry_count, 1);
    assert!(
        added
            .rendered_block
            .as_deref()
            .unwrap()
            .contains("MEMORY (your personal notes)")
    );
    assert_eq!(events_with_action(&handle, "curated_add"), 1);
    let patched = port
        .curated(CuratedMemoryRequest {
            target: "memory".into(),
            action: "patch".into(),
            content: None,
            old_text: Some("sqlite".into()),
            new_text: Some("postgres".into()),
        })
        .unwrap();
    assert_eq!(patched.entries, vec!["the project uses postgres"]);
    let removed = port
        .curated(CuratedMemoryRequest {
            target: "memory".into(),
            action: "remove".into(),
            content: None,
            old_text: Some("postgres".into()),
            new_text: None,
        })
        .unwrap();
    assert!(removed.entries.is_empty());
    assert!(removed.rendered_block.is_none());
    let over = port
        .curated(CuratedMemoryRequest {
            target: "user".into(),
            action: "add".into(),
            content: Some("x".repeat(1400)),
            old_text: None,
            new_text: None,
        })
        .unwrap_err();
    assert!(over.contains("USER.md"), "{over}");
    assert!(over.contains("over limit"), "{over}");
    let file = fs::read_to_string(home.join("memory/MEMORY.md")).unwrap();
    assert!(file.is_empty(), "remove persisted live state: {file:?}");

    // Queued agent save -> pending -> approve -> memory created + events.
    let queued = port
        .save(MemorySaveRequest {
            content: "queued durable fact".into(),
            scope: Some("global".into()),
            tags: vec![],
            evidence_paths: vec![],
            sensitivity: None,
            review: true,
        })
        .unwrap();
    assert!(queued.queued);
    let pending_id = queued.pending_id.expect("pending id");
    assert_eq!(events_with_action(&handle, "queued"), 1);
    let pending = memory_control::pending_reviews(&config, &home).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, pending_id);
    let approved =
        memory_control::approve_review(&config, &home, &work, Some(&handle.id()), &pending_id, 200)
            .unwrap();
    assert_eq!(approved.content, "queued durable fact");
    assert_eq!(approved.trust.as_str(), "unverified");
    assert!(
        memory_control::pending_reviews(&config, &home)
            .unwrap()
            .is_empty()
    );
    assert_eq!(events_with_action(&handle, "saved"), 1);

    // User forget via control API.
    let forgotten = memory_control::forget_memory(
        &config,
        &home,
        &work,
        Some(&handle.id()),
        &approved.id,
        Some("cleanup"),
        201,
    )
    .unwrap();
    assert!(matches!(
        forgotten,
        memory_control::MemoryForgetOutcome::Forgotten(_)
    ));

    // Export excludes secret records and writes valid JSON at a custom path.
    let store_dir = home.join("memory");
    let secret_port = memory_runtime::memory_port(&handle, &config, &work).unwrap();
    secret_port
        .save(MemorySaveRequest {
            content: "export secret value".into(),
            scope: Some("global".into()),
            tags: vec![],
            evidence_paths: vec![],
            sensitivity: Some("secret".into()),
            review: false,
        })
        .unwrap();
    let normal = secret_port
        .save(MemorySaveRequest {
            content: "export normal value".into(),
            scope: Some("global".into()),
            tags: vec![],
            evidence_paths: vec![],
            sensitivity: None,
            review: false,
        })
        .unwrap()
        .record
        .unwrap();
    let exported = memory_control::export_memories(
        &config,
        &home,
        &work,
        Some(&handle.id()),
        Some("out/memories.json"),
        300,
    )
    .unwrap();
    let path = work.join("out/memories.json");
    assert_eq!(exported.path, path);
    let text = fs::read_to_string(&path).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(doc["format"], "omnicode.memory.export");
    assert_eq!(doc["version"], 1);
    assert_eq!(doc["exported_at"], 300);
    let memories = doc["memories"].as_array().unwrap();
    assert!(memories.iter().any(|m| m["id"] == normal.id));
    assert!(!text.contains("export secret value"));
    assert!(store_dir.join("memory.json").exists());
}

#[test]
fn config_max_content_chars_and_directory_resolution_apply() {
    let (_dir, home, work, handle) = setup();
    let mut config = Config::default();
    config.memory.max_content_chars = Some(5);
    let settings = memory_runtime::settings_for(&config, &home);
    assert_eq!(settings.max_content_chars, 5);
    let port = memory_runtime::memory_port(&handle, &config, &work).expect("enabled");
    let error = port
        .save(MemorySaveRequest {
            content: "123456".into(),
            scope: None,
            tags: vec![],
            evidence_paths: vec![],
            sensitivity: None,
            review: false,
        })
        .unwrap_err();
    assert!(error.contains("exceeds 5 characters"), "{error}");

    let custom_dir = home.join("custom-memory");
    config.memory.max_content_chars = Some(100);
    config.memory.dir = Some("custom-memory".into());
    let custom_port = memory_runtime::memory_port(&handle, &config, &work).unwrap();
    custom_port
        .save(MemorySaveRequest {
            content: "custom dir fact".into(),
            scope: Some("global".into()),
            tags: vec![],
            evidence_paths: vec![],
            sensitivity: None,
            review: false,
        })
        .unwrap();
    assert!(custom_dir.join("memory.json").exists());
    let listed = memory_control::list_memories(
        &config,
        &home,
        &work,
        Some(&handle.id()),
        None,
        Some("active"),
        None,
    )
    .unwrap();
    assert_eq!(listed.records.len(), 1);
    assert_eq!(listed.records[0].content, "custom dir fact");
    // Disabled via experimental flag hides everything in control views.
    let mut disabled = config.clone();
    disabled.experimental.memory = Some(false);
    let view = memory_control::list_memories(
        &disabled,
        &home,
        &work,
        Some(&handle.id()),
        None,
        None,
        None,
    )
    .unwrap();
    assert!(!view.enabled);
    assert!(memory_runtime::memory_port(&handle, &disabled, &work).is_none());
}
