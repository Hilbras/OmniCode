//! Write/Edit guards, append, CRLF preserve, sensitive refusal and shared
//! FileReadCache across turns (spec 0021a).

use std::sync::Arc;

use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::{Registry, Scheduler, builtins};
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

fn bump_backdated(path: &std::path::Path) {
    // Ensure the on-disk change is visible through mtime/size/hash checks.
    let content = std::fs::read_to_string(path).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    std::fs::write(path, format!("{content}!")).unwrap();
}

#[tokio::test]
async fn write_new_overwrite_append_and_read_before_write_guards() {
    let dir = tempfile::tempdir().unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    // New files are exempt and parents are created.
    let new = call(
        &sched,
        &registry,
        &ctx,
        "Write",
        json!({"path": "nested/new.txt", "content": "one\ntwo"}),
    )
    .await;
    assert!(
        !new.is_error && new.content.contains("Wrote 7 bytes"),
        "{}",
        new.content
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("nested/new.txt")).unwrap(),
        "one\ntwo"
    );

    // Append adds no newline; prior write/read snapshot allows it.
    let appended = call(
        &sched,
        &registry,
        &ctx,
        "Write",
        json!({"path": "nested/new.txt", "content": "X", "mode": "append"}),
    )
    .await;
    assert!(
        !appended.is_error && appended.content.contains("Appended 1 bytes"),
        "{}",
        appended.content
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("nested/new.txt")).unwrap(),
        "one\ntwoX"
    );

    // Existing file without prior Read in this session is rejected.
    std::fs::write(dir.path().join("existing.txt"), "old").unwrap();
    let fresh = ToolContext::new(dir.path());
    let unread = call(
        &sched,
        &registry,
        &fresh,
        "Write",
        json!({"path": "existing.txt", "content": "new"}),
    )
    .await;
    assert!(unread.is_error, "{}", unread.content);
    assert!(
        unread.content.contains("FILE_NOT_READ"),
        "{}",
        unread.content
    );
    let unread_append = call(
        &sched,
        &registry,
        &fresh,
        "Write",
        json!({"path": "existing.txt", "content": "more", "mode": "append"}),
    )
    .await;
    assert!(unread_append.is_error && unread_append.content.contains("FILE_NOT_READ"));

    // After Read, Write succeeds; after an external change it is stale.
    let _ = call(
        &sched,
        &registry,
        &fresh,
        "Read",
        json!({"path": "existing.txt"}),
    )
    .await;
    let overwrite = call(
        &sched,
        &registry,
        &fresh,
        "Write",
        json!({"path": "existing.txt", "content": "fresh"}),
    )
    .await;
    assert!(!overwrite.is_error, "{}", overwrite.content);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("existing.txt")).unwrap(),
        "fresh"
    );

    bump_backdated(&dir.path().join("existing.txt"));
    let stale = call(
        &sched,
        &registry,
        &fresh,
        "Write",
        json!({"path": "existing.txt", "content": "stale-write"}),
    )
    .await;
    assert!(
        stale.is_error && stale.content.contains("FILE_CHANGED_SINCE_READ"),
        "{}",
        stale.content
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("existing.txt")).unwrap(),
        "fresh!"
    );
    let _ = call(
        &sched,
        &registry,
        &fresh,
        "Read",
        json!({"path": "existing.txt"}),
    )
    .await;
    let retry = call(
        &sched,
        &registry,
        &fresh,
        "Write",
        json!({"path": "existing.txt", "content": "ok", "mode": "append"}),
    )
    .await;
    assert!(!retry.is_error, "{}", retry.content);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("existing.txt")).unwrap(),
        "fresh!ok"
    );

    let bad_mode = call(
        &sched,
        &registry,
        &fresh,
        "Write",
        json!({"path": "existing.txt", "content": "x", "mode": "bogus"}),
    )
    .await;
    assert!(
        bad_mode.is_error && bad_mode.content.contains("mode"),
        "{}",
        bad_mode.content
    );
}

#[tokio::test]
async fn edit_guards_unique_replace_all_crlf_and_stale() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("e.txt");
    std::fs::write(&path, "alpha beta alpha\ngamma\n").unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let unread = call(
        &sched,
        &registry,
        &ctx,
        "Edit",
        json!({"path": "e.txt", "old_string": "beta", "new_string": "BETA"}),
    )
    .await;
    assert!(
        unread.is_error && unread.content.contains("FILE_NOT_READ"),
        "{}",
        unread.content
    );

    let _ = call(&sched, &registry, &ctx, "Read", json!({"path": "e.txt"})).await;

    let same = call(
        &sched,
        &registry,
        &ctx,
        "Edit",
        json!({"path": "e.txt", "old_string": "beta", "new_string": "beta"}),
    )
    .await;
    assert!(
        same.is_error && same.content.contains("exactly the same"),
        "{}",
        same.content
    );

    let missing = call(
        &sched,
        &registry,
        &ctx,
        "Edit",
        json!({"path": "e.txt", "old_string": "zzz", "new_string": "x"}),
    )
    .await;
    assert!(
        missing.is_error && missing.content.contains("not found"),
        "{}",
        missing.content
    );

    let ambiguous = call(
        &sched,
        &registry,
        &ctx,
        "Edit",
        json!({"path": "e.txt", "old_string": "alpha", "new_string": "A"}),
    )
    .await;
    assert!(
        ambiguous.is_error && ambiguous.content.contains("not unique"),
        "{}",
        ambiguous.content
    );
    assert!(
        ambiguous.content.contains("replace_all=true"),
        "{}",
        ambiguous.content
    );

    // Consecutive Edit works because the cache records the updated snapshot.
    let first = call(
        &sched,
        &registry,
        &ctx,
        "Edit",
        json!({"path": "e.txt", "old_string": "gamma", "new_string": "delta"}),
    )
    .await;
    assert!(!first.is_error, "{}", first.content);
    let all = call(
        &sched,
        &registry,
        &ctx,
        "Edit",
        json!({"path": "e.txt", "old_string": "alpha", "new_string": "A", "replace_all": true}),
    )
    .await;
    assert!(
        !all.is_error && all.content.contains("replaced 2"),
        "{}",
        all.content
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "A beta A\ndelta\n");

    // External change after the edit's recorded snapshot is rejected.
    bump_backdated(&path);
    let stale = call(
        &sched,
        &registry,
        &ctx,
        "Edit",
        json!({"path": "e.txt", "old_string": "delta", "new_string": "D"}),
    )
    .await;
    assert!(
        stale.is_error && stale.content.contains("FILE_CHANGED_SINCE_READ"),
        "{}",
        stale.content
    );

    // Pure CRLF files match LF input and preserve CRLF on write.
    let crlf = dir.path().join("crlf.txt");
    std::fs::write(&crlf, "one\r\ntwo\r\n").unwrap();
    let crlf_ctx = ToolContext::new(dir.path());
    let read_crlf = call(
        &sched,
        &registry,
        &crlf_ctx,
        "Read",
        json!({"path": "crlf.txt"}),
    )
    .await;
    assert!(
        read_crlf.content.contains("1\tone"),
        "{}",
        read_crlf.content
    );
    assert!(
        !read_crlf.content.contains("one\\r"),
        "{}",
        read_crlf.content
    );
    let edit_crlf = call(
        &sched,
        &registry,
        &crlf_ctx,
        "Edit",
        json!({"path": "crlf.txt", "old_string": "one\ntwo", "new_string": "ONE\nTWO"}),
    )
    .await;
    assert!(!edit_crlf.is_error, "{}", edit_crlf.content);
    assert_eq!(std::fs::read_to_string(&crlf).unwrap(), "ONE\r\nTWO\r\n");

    // UTF-16 files read fine but Edit expects UTF-8.
    let mut le = vec![0xFF, 0xFE];
    for unit in "wide\n".encode_utf16() {
        le.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(dir.path().join("wide.txt"), le).unwrap();
    let wide_ctx = ToolContext::new(dir.path());
    let _ = call(
        &sched,
        &registry,
        &wide_ctx,
        "Read",
        json!({"path": "wide.txt"}),
    )
    .await;
    let wide_edit = call(
        &sched,
        &registry,
        &wide_ctx,
        "Edit",
        json!({"path": "wide.txt", "old_string": "wide", "new_string": "WIDE"}),
    )
    .await;
    assert!(
        wide_edit.is_error && wide_edit.content.contains("not UTF-8"),
        "{}",
        wide_edit.content
    );

    // Write and Edit refuse sensitive paths.
    std::fs::write(dir.path().join(".env"), "A=1\n").unwrap();
    let sensitive_ctx = ToolContext::new(dir.path());
    for (tool, args) in [
        ("Write", json!({"path": ".env", "content": "B=2"})),
        (
            "Edit",
            json!({"path": ".env", "old_string": "A=1", "new_string": "B=2"}),
        ),
    ] {
        let res = call(&sched, &registry, &sensitive_ctx, tool, args).await;
        assert!(
            res.is_error && res.content.contains("sensitive-file pattern"),
            "{}",
            res.content
        );
    }
}
