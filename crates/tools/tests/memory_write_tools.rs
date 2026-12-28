//! Memory save + curated `memory` tool tests (spec 0022c).

mod memory_common;

use std::sync::Arc;

use memory_common::{FakeMemoryPort, record};
use omnicode_tools::ToolContext;
use omnicode_tools::builtins::registry_with_memory;
use omnicode_tools::memory_port::{CuratedMemoryResult, MemorySaveResult};
use serde_json::json;

#[tokio::test]
async fn memory_save_validates_trust_scope_and_secret_flags() {
    let tool = registry_with_memory()
        .resolve("memory_save")
        .unwrap()
        .tool
        .clone();
    let port = Arc::new(FakeMemoryPort::new());
    let ctx = port.ctx();

    for args in [
        json!({"content": "save this", "trust": "verified"}),
        json!({"content": "save this", "legal_hold": true}),
        json!({"content": "save this", "legalHold": true}),
    ] {
        let result = tool.execute(args, &ctx).await;
        assert!(result.is_error);
        assert_eq!(
            result.content,
            "memory_save cannot set trust or legal_hold; agent-authored memories always start unverified."
        );
    }
    for (args, expected) in [
        (
            json!({"content": "  "}),
            "Provide the memory content to save.",
        ),
        (
            json!({"content": "x", "scope": "bogus"}),
            "Invalid scope 'bogus'. Use: global, workspace, repository, session, channel.",
        ),
        (
            json!({"content": "x", "sensitivity": "classified"}),
            "Invalid sensitivity 'classified'. Use: normal, secret.",
        ),
        (
            json!({"content": "x", "review": "yes"}),
            "review must be a boolean.",
        ),
        (
            json!({"content": "x", "tags": [1]}),
            "tags must be an array of strings.",
        ),
        (
            json!({"content": "x", "evidence": "file"}),
            "evidence must be an array of strings.",
        ),
    ] {
        let result = tool.execute(args, &ctx).await;
        assert!(result.is_error);
        assert_eq!(result.content, expected);
    }
    assert!(port.saves.lock().unwrap().is_empty());

    let mut saved_record = record(
        "mem_saved",
        "project uses sqlite",
        "unverified",
        "repository",
        false,
    );
    saved_record.tags = vec!["db".into(), "architecture".into()];
    *port.save_result.lock().unwrap() = Some(Ok(MemorySaveResult {
        record: Some(saved_record),
        pending_id: None,
        queued: false,
        message: String::new(),
    }));
    let saved = tool
        .execute(
            json!({
                "content": "  project uses sqlite  ",
                "scope": "repository",
                "tags": ["db", "architecture"],
                "evidence": ["Cargo.toml"]
            }),
            &ctx,
        )
        .await;
    assert!(!saved.is_error, "{}", saved.content);
    assert!(saved.content.contains("memory save status: stored"));
    assert!(saved.content.contains(
        "id=mem_saved trust=unverified scope=repository sensitivity=normal tags=db,architecture"
    ));
    assert!(
        saved
            .content
            .contains("Unverified: run /memory confirm mem_saved to make it auto-injected.")
    );
    assert_eq!(saved.metadata.as_ref().unwrap()["secret_flagged"], false);
    {
        let saves = port.saves.lock().unwrap();
        assert_eq!(saves.len(), 1);
        assert_eq!(saves[0].content, "project uses sqlite");
        assert_eq!(saves[0].scope.as_deref(), Some("repository"));
        assert_eq!(saves[0].tags, vec!["db", "architecture"]);
        assert_eq!(saves[0].evidence_paths, vec!["Cargo.toml"]);
        assert_eq!(saves[0].sensitivity, None);
        assert!(!saves[0].review);
    }

    // Secret-like content is detected and forced to sensitivity=secret.
    *port.save_result.lock().unwrap() = Some(Ok(MemorySaveResult {
        record: Some({
            let mut view = record(
                "mem_secret_in",
                "api key",
                "unverified",
                "repository",
                false,
            );
            view.sensitivity = "secret".into();
            view
        }),
        pending_id: None,
        queued: false,
        message: String::new(),
    }));
    let secret = tool
        .execute(
            json!({"content": "the api key is sk-proj-abcdefghijklmnopqrstuvwx"}),
            &ctx,
        )
        .await;
    assert!(!secret.is_error, "{}", secret.content);
    assert_eq!(secret.metadata.as_ref().unwrap()["secret_flagged"], true);
    assert!(secret.content.contains("Stored with sensitivity=secret"));
    {
        let saves = port.saves.lock().unwrap();
        assert_eq!(saves.last().unwrap().sensitivity.as_deref(), Some("secret"));
    }

    // Explicit secret sensitivity is accepted and warned.
    *port.save_result.lock().unwrap() = Some(Ok(MemorySaveResult {
        record: Some({
            let mut view = record("mem_secret", "private note", "unverified", "global", false);
            view.sensitivity = "secret".into();
            view
        }),
        pending_id: None,
        queued: false,
        message: String::new(),
    }));
    let explicit = tool
        .execute(
            json!({"content": "private note", "sensitivity": "secret"}),
            &ctx,
        )
        .await;
    assert!(!explicit.is_error);
    assert!(
        explicit
            .content
            .contains("will never be injected or sent to a provider")
    );

    // review=true returns the queued pending id.
    *port.save_result.lock().unwrap() = Some(Ok(MemorySaveResult {
        record: None,
        pending_id: Some("rev_12345678".into()),
        queued: true,
        message: "Pending user approval. Run /memory approve <id> to store it.".into(),
    }));
    let queued = tool
        .execute(json!({"content": "queued fact", "review": true}), &ctx)
        .await;
    assert!(!queued.is_error);
    assert!(
        queued
            .content
            .contains("memory save status: queued\nid=rev_12345678")
    );
    assert_eq!(queued.metadata.as_ref().unwrap()["pending"], true);
    assert_eq!(
        queued.metadata.as_ref().unwrap()["pending_id"],
        "rev_12345678"
    );
    assert!(port.saves.lock().unwrap().last().unwrap().review);

    *port.save_result.lock().unwrap() = Some(Err("ContentTooLong".into()));
    let failed = tool.execute(json!({"content": "x"}), &ctx).await;
    assert!(failed.is_error);
    assert_eq!(failed.content, "ContentTooLong");
    let no_port = tool
        .execute(json!({"content": "x"}), &ToolContext::new("/tmp"))
        .await;
    assert_eq!(no_port.content, "memory port unavailable");
}

#[tokio::test]
async fn curated_memory_tool_validates_and_shows_live_state() {
    let tool = registry_with_memory()
        .resolve("memory")
        .unwrap()
        .tool
        .clone();
    let port = Arc::new(FakeMemoryPort::new());
    let ctx = port.ctx();

    for (args, expected) in [
        (
            json!({"action": "add", "content": "x"}),
            "Missing required target. Retry with target='memory' or target='user'.",
        ),
        (
            json!({"target": "other", "action": "add", "content": "x"}),
            "Invalid memory target 'other'. Use 'memory' or 'user'.",
        ),
        (
            json!({"target": "memory"}),
            "Missing required parameter: 'action', one of add/patch/remove.",
        ),
        (
            json!({"target": "memory", "action": "add"}),
            "Content is required for 'add' action.",
        ),
        (
            json!({"target": "memory", "action": "patch", "content": "new"}),
            "'patch' needs old_text — a unique substring of the entry to patch.",
        ),
        (
            json!({"target": "memory", "action": "patch", "old_text": "old"}),
            "content (the new text for the old_text span) is required for 'patch' action. Use remove to delete an entry.",
        ),
        (
            json!({"target": "user", "action": "remove"}),
            "'remove' needs old_text — a unique substring of the entry to remove.",
        ),
        (
            json!({"target": "memory", "action": "replace", "old_text": "a", "content": "b"}),
            "'replace' is not available; use 'patch': old_text is the exact span to change and content is its replacement.",
        ),
        (
            json!({"target": "memory", "action": "rename"}),
            "Unknown action 'rename'. Use: add, patch, remove.",
        ),
    ] {
        let result = tool.execute(args, &ctx).await;
        assert!(result.is_error, "expected error {expected}");
        assert_eq!(result.content, expected);
    }
    assert!(port.curated.lock().unwrap().is_empty());

    let added = tool
        .execute(
            json!({"target": "memory", "action": "add", "content": "  the project uses sqlite  "}),
            &ctx,
        )
        .await;
    assert!(!added.is_error, "{}", added.content);
    assert!(added.content.contains("memory status: updated"));
    assert!(added.content.contains("target=memory action=add"));
    assert!(added.content.contains("entries: 1"));
    assert!(added.content.contains("usage: 1% — 23/2,200 chars"));
    assert!(added.content.contains("MEMORY (your personal notes)"));
    assert_eq!(added.output.as_ref().unwrap()["success"], true);
    assert_eq!(added.output.as_ref().unwrap()["entry_count"], 1);
    {
        let requests = port.curated.lock().unwrap();
        assert_eq!(requests[0].target, "memory");
        assert_eq!(requests[0].action, "add");
        assert_eq!(
            requests[0].content.as_deref(),
            Some("the project uses sqlite")
        );
    }

    let patched = tool
        .execute(
            json!({
                "target": "user",
                "action": "patch",
                "old_text": "dark",
                "new_text": "light"
            }),
            &ctx,
        )
        .await;
    assert!(!patched.is_error, "{}", patched.content);
    {
        let requests = port.curated.lock().unwrap();
        let last = requests.last().unwrap();
        assert_eq!(last.target, "user");
        assert_eq!(last.action, "patch");
        assert_eq!(last.old_text.as_deref(), Some("dark"));
        assert_eq!(last.content.as_deref(), Some("light"));
        assert!(last.new_text.is_none());
    }

    let removed = tool
        .execute(
            json!({"target": "memory", "action": "remove", "old_text": "sqlite"}),
            &ctx,
        )
        .await;
    assert!(!removed.is_error);

    // Unchanged add (duplicate) is rendered without error.
    *port.curated_result.lock().unwrap() = Some(Ok(CuratedMemoryResult {
        target: "memory".into(),
        action: "add".into(),
        changed: false,
        message: "Entry already exists (no duplicate added).".into(),
        usage: "1% — 23/2,200 chars".into(),
        entry_count: 1,
        entries: vec!["the project uses sqlite".into()],
        rendered_block: None,
    }));
    let duplicate = tool
        .execute(
            json!({"target": "memory", "action": "add", "content": "the project uses sqlite"}),
            &ctx,
        )
        .await;
    assert!(!duplicate.is_error);
    assert!(duplicate.content.contains("memory status: unchanged"));
    assert!(duplicate.content.contains("MEMORY.md is empty."));

    // Over-limit errors pass through the port verbatim.
    *port.curated_result.lock().unwrap() = Some(Err(
        "would put MEMORY.md at 2303/2200 chars: over limit by 103 chars; shorten or remove entries"
            .into(),
    ));
    let over = tool
        .execute(
            json!({"target": "memory", "action": "add", "content": "more"}),
            &ctx,
        )
        .await;
    assert!(over.is_error);
    assert!(over.content.contains("over limit by 103 chars"));

    let no_port = tool
        .execute(
            json!({"target": "memory", "action": "add", "content": "x"}),
            &ToolContext::new("/tmp"),
        )
        .await;
    assert_eq!(no_port.content, "memory port unavailable");
}
