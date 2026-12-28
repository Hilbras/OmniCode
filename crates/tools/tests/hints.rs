//! Subdirectory AGENTS.md hint tests (spec 0042c).

use std::sync::Arc;

use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::hints::{HintCache, MAX_HINT_BYTES, hash_bytes};
use omnicode_tools::{Scheduler, builtins};
use serde_json::json;

fn read_request(id: &str, path: &std::path::Path) -> CallRequest {
    CallRequest {
        call_id: id.into(),
        name: "Read".into(),
        args: json!({"path": path.to_string_lossy()}),
    }
}

fn ctx_with(cache: &Arc<HintCache>) -> ToolContext {
    let mut ctx = ToolContext::new(cache.workdir());
    ctx.hint_cache = Some(cache.clone());
    ctx
}

#[tokio::test]
async fn hints_append_within_workdir_and_skip_startup_unchanged() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("work");
    let sub = root.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(root.join("AGENTS.md"), "ROOT-RULE").unwrap();
    std::fs::write(sub.join("AGENTS.md"), "SUB-RULE-V1").unwrap();
    std::fs::write(sub.join("file.txt"), "hello\n").unwrap();

    let cache = Arc::new(HintCache::new(&root));
    cache.seed_startup(root.join("AGENTS.md"), hash_bytes(b"ROOT-RULE"));
    let ctx = ctx_with(&cache);
    let registry = Arc::new(builtins::registry());
    let scheduler = Scheduler::new();
    let file = sub.join("file.txt");

    // First read: sub hint delivered, startup root hint skipped.
    let first = scheduler
        .run_one(&registry, &read_request("1", &file), &ctx)
        .await;
    assert!(!first.is_error, "{}", first.content);
    assert!(first.content.contains("hello"));
    assert!(first.content.contains("SUB-RULE-V1"), "{}", first.content);
    assert!(!first.content.contains("ROOT-RULE"), "{}", first.content);
    assert!(first.content.contains("## AGENTS.md hints"));

    // Same file again: unchanged hint is not repeated.
    let second = scheduler
        .run_one(&registry, &read_request("2", &file), &ctx)
        .await;
    assert!(second.content.contains("hello"));
    assert!(
        !second.content.contains("SUB-RULE-V1"),
        "{}",
        second.content
    );

    // Content change invalidates the cache and delivers the updated hint.
    std::fs::write(sub.join("AGENTS.md"), "SUB-RULE-V2").unwrap();
    let third = scheduler
        .run_one(&registry, &read_request("3", &file), &ctx)
        .await;
    assert!(third.content.contains("SUB-RULE-V2"), "{}", third.content);
    assert!(!third.content.contains("SUB-RULE-V1"), "{}", third.content);
    let fourth = scheduler
        .run_one(&registry, &read_request("4", &file), &ctx)
        .await;
    assert!(
        !fourth.content.contains("SUB-RULE-V2"),
        "{}",
        fourth.content
    );

    // A startup file that changed is delivered with its new content only.
    std::fs::write(root.join("AGENTS.md"), "ROOT-RULE-V2").unwrap();
    let fifth = scheduler
        .run_one(&registry, &read_request("5", &file), &ctx)
        .await;
    assert!(fifth.content.contains("ROOT-RULE-V2"), "{}", fifth.content);
    assert!(!fifth.content.contains("ROOT-RULE\n"), "{}", fifth.content);
    assert!(!fifth.content.contains("SUB-RULE-V2"), "{}", fifth.content);
}

#[tokio::test]
async fn hints_outside_workdir_are_rejected_and_write_edit_use_hints() {
    let temp = tempfile::tempdir().unwrap();
    let work = temp.path().join("work");
    let outside = temp.path().join("outside");
    let src = work.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("AGENTS.md"), "OUTSIDE-RULE").unwrap();
    std::fs::write(outside.join("file.txt"), "secret").unwrap();
    std::fs::write(work.join("AGENTS.md"), "ROOT-RULE").unwrap();
    std::fs::write(src.join("AGENTS.md"), "SRC-RULE").unwrap();
    std::fs::write(work.join("rootfile.txt"), "root").unwrap();

    let cache = Arc::new(HintCache::new(&work));
    let ctx = ctx_with(&cache);
    let registry = Arc::new(builtins::registry());
    let scheduler = Scheduler::new();

    // Outside the workdir: no hints, ever.
    assert!(cache.hints_for(&outside.join("file.txt")).is_none());
    let outside_read = scheduler
        .run_one(
            &registry,
            &read_request("1", &outside.join("file.txt")),
            &ctx,
        )
        .await;
    assert!(!outside_read.is_error, "{}", outside_read.content);
    assert!(
        !outside_read.content.contains("OUTSIDE-RULE"),
        "{}",
        outside_read.content
    );
    assert!(!outside_read.content.contains("AGENTS.md hints"));

    // File at the workdir root sees only the root hint (never child hints).
    let root_read = scheduler
        .run_one(
            &registry,
            &read_request("2", &work.join("rootfile.txt")),
            &ctx,
        )
        .await;
    assert!(
        root_read.content.contains("ROOT-RULE"),
        "{}",
        root_read.content
    );
    assert!(
        !root_read.content.contains("SRC-RULE"),
        "{}",
        root_read.content
    );

    // Write a new file in src -> src hint appended (root hint already seen).
    let write = scheduler
        .run_one(
            &registry,
            &CallRequest {
                call_id: "3".into(),
                name: "Write".into(),
                args: json!({"path": src.join("new.txt").to_string_lossy(), "content": "abc"}),
            },
            &ctx,
        )
        .await;
    assert!(!write.is_error, "{}", write.content);
    assert!(write.content.contains("SRC-RULE"), "{}", write.content);

    // Edit the same dir: hint already delivered, output stays clean.
    let edit = scheduler
        .run_one(
            &registry,
            &CallRequest {
                call_id: "4".into(),
                name: "Edit".into(),
                args: json!({
                    "path": src.join("new.txt").to_string_lossy(),
                    "old_string": "abc",
                    "new_string": "abd",
                }),
            },
            &ctx,
        )
        .await;
    assert!(!edit.is_error, "{}", edit.content);
    assert!(edit.content.contains("replaced"), "{}", edit.content);
    assert!(!edit.content.contains("SRC-RULE"), "{}", edit.content);
}

#[tokio::test]
async fn hint_cap_keeps_head_tail_and_truncation_marker() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("work");
    let sub = root.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let mut big = String::new();
    big.push_str("HEAD-AGENT-MARKER\n");
    big.push_str(&"A".repeat(40 * 1024));
    big.push_str("\nTAIL-AGENT-MARKER\n");
    std::fs::write(sub.join("AGENTS.md"), &big).unwrap();
    std::fs::write(sub.join("file.txt"), "x").unwrap();

    let cache = Arc::new(HintCache::new(&root));
    let ctx = ctx_with(&cache);
    let registry = Arc::new(builtins::registry());
    let scheduler = Scheduler::new();
    let result = scheduler
        .run_one(&registry, &read_request("1", &sub.join("file.txt")), &ctx)
        .await;
    assert!(!result.is_error, "{}", result.content);
    let hint_start = result
        .content
        .find("## AGENTS.md hints")
        .expect("hint block present");
    let hint = &result.content[hint_start..];
    assert!(hint.contains("HEAD-AGENT-MARKER"));
    assert!(hint.contains("TAIL-AGENT-MARKER"));
    assert!(hint.contains("AGENTS.md hint truncated"));
    assert!(
        hint.len() <= MAX_HINT_BYTES + 256,
        "hint block too large: {} bytes",
        hint.len()
    );
}
