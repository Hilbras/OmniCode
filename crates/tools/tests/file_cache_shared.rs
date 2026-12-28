//! Shared FileReadCache across tool contexts/turns (spec 0021a).

use std::sync::Arc;

use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::{FileReadCache, Registry, Scheduler, builtins};
use serde_json::{Value, json};

fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

async fn call(
    sched: &Scheduler,
    registry: &Arc<Registry>,
    ctx: &ToolContext,
    name: &str,
    args: Value,
) -> omnicode_tools::ToolResult {
    sched
        .run_one(
            registry,
            &CallRequest {
                call_id: "c".into(),
                name: name.into(),
                args,
            },
            ctx,
        )
        .await
}

#[tokio::test]
async fn file_cache_shared_across_contexts_and_turns() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shared.txt");
    std::fs::write(&path, "hello\n").unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let shared = Arc::new(FileReadCache::new());

    // Turn 1 context reads; turn 2 context shares the session cache.
    let turn1 = ToolContext::new(dir.path()).with_file_cache(shared.clone());
    let _ = call(
        &sched,
        &registry,
        &turn1,
        "Read",
        json!({"path": "shared.txt"}),
    )
    .await;
    let turn2 = ToolContext::new(dir.path()).with_file_cache(shared.clone());
    let edit = call(
        &sched,
        &registry,
        &turn2,
        "Edit",
        json!({"path": "shared.txt", "old_string": "hello", "new_string": "hi"}),
    )
    .await;
    assert!(!edit.is_error, "{}", edit.content);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hi\n");

    // A fresh isolated context (new session) must read before editing.
    let isolated = ToolContext::new(dir.path());
    let blocked = call(
        &sched,
        &registry,
        &isolated,
        "Edit",
        json!({"path": "shared.txt", "old_string": "hi", "new_string": "yo"}),
    )
    .await;
    assert!(
        blocked.is_error && blocked.content.contains("FILE_NOT_READ"),
        "{}",
        blocked.content
    );

    // Exported/imported cache is replay-safe for a new context.
    let exported = shared.export();
    let restored = FileReadCache::new();
    restored.import(exported);
    let replay_ctx = ToolContext::new(dir.path()).with_file_cache(Arc::new(restored));
    let replayed = call(
        &sched,
        &registry,
        &replay_ctx,
        "Edit",
        json!({"path": "shared.txt", "old_string": "hi", "new_string": "hey"}),
    )
    .await;
    assert!(!replayed.is_error, "{}", replayed.content);
}
