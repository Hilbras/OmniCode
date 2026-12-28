//! Grep multiline and ignore-rule tests (spec 0021b).

mod grep_common;

use grep_common::{fixture, grep, registry};
use omnicode_tools::Scheduler;
use omnicode_tools::contract::ToolContext;
use serde_json::json;

#[tokio::test]
async fn grep_multiline_ignore_rules_and_include_ignored() {
    let dir = fixture();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let single = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "start\\nneedle", "path": "multiline.txt"}),
    )
    .await;
    assert_eq!(single.content, "(no matches)");
    let multi = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "start\\nneedle", "path": "multiline.txt", "multiline": true}),
    )
    .await;
    assert!(!multi.is_error, "{}", multi.content);
    assert!(
        multi.content.contains("multiline.txt:1:start"),
        "{}",
        multi.content
    );
    assert!(
        multi.content.contains("multiline.txt:2:needle"),
        "{}",
        multi.content
    );
    assert!(
        !multi.content.contains("multiline.txt:3:end"),
        "{}",
        multi.content
    );

    for skipped in [
        "ignored/skip.rs",
        "ignore_by_dot_ignore.txt",
        "ignore_by_rgignore.txt",
    ] {
        assert!(!multi.content.contains(skipped));
        assert!(!single.content.contains(skipped));
    }
    let normal = grep(&sched, &registry, &ctx, json!({"pattern": "needle"})).await;
    for skipped in [
        "ignored/skip.rs",
        "ignore_by_dot_ignore.txt",
        "ignore_by_rgignore.txt",
    ] {
        assert!(
            !normal.content.contains(skipped),
            "default ignored {skipped}\n{}",
            normal.content
        );
    }
    let included = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "include_ignored": true}),
    )
    .await;
    for wanted in [
        "ignored/skip.rs",
        "ignore_by_dot_ignore.txt",
        "ignore_by_rgignore.txt",
    ] {
        assert!(
            included.content.contains(wanted),
            "missing {wanted}\n{}",
            included.content
        );
    }
    assert!(
        !included.content.contains("SECRET=needle"),
        "{}",
        included.content
    );
    assert!(!included.content.contains(".env:"), "{}", included.content);
    assert!(
        !included.content.contains(".git/config"),
        "{}",
        included.content
    );
    assert!(
        included
            .content
            .contains("Filtered 1 sensitive file(s): .env"),
        "{}",
        included.content
    );
}
