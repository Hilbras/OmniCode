//! Grep acceptance tests (spec 0021b): modes, context, filters, pagination.

mod grep_common;

use grep_common::{fixture, grep, registry};
use omnicode_tools::Scheduler;
use omnicode_tools::contract::ToolContext;
use serde_json::json;

#[tokio::test]
async fn grep_content_flags_context_and_filters() {
    let dir = fixture();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let default = grep(&sched, &registry, &ctx, json!({"pattern": "needle"})).await;
    assert!(!default.is_error, "{}", default.content);
    assert!(
        default
            .content
            .contains("src/main.rs:2:    println!(\"needle\");"),
        "{}",
        default.content
    );
    assert!(
        default.content.contains("src/lib.rs:1:// needle in lib"),
        "{}",
        default.content
    );
    assert!(
        default.content.contains("sub/beta.txt:2:needle in txt"),
        "{}",
        default.content
    );
    assert!(!default.content.contains(".env:"), "{}", default.content);
    assert!(
        !default.content.contains("SECRET=needle"),
        "{}",
        default.content
    );
    assert!(
        !default.content.contains(".git/config"),
        "{}",
        default.content
    );
    assert!(
        default
            .content
            .contains("Filtered 1 sensitive file(s): .env"),
        "{}",
        default.content
    );

    let insensitive = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "-i": true}),
    )
    .await;
    assert!(
        insensitive
            .content
            .contains("visible.txt:1:Needle uppercase"),
        "{}",
        insensitive.content
    );
    assert!(!default.content.contains("visible.txt:1:Needle uppercase"));

    let plain = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "path": "src/main.rs", "-n": false}),
    )
    .await;
    assert!(!plain.is_error, "{}", plain.content);
    assert!(
        plain
            .content
            .contains("src/main.rs:    println!(\"needle\");"),
        "{}",
        plain.content
    );
    assert!(
        !plain.content.contains("src/main.rs:2:"),
        "{}",
        plain.content
    );

    let context = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "println!", "path": "src/main.rs", "-A": 1, "-B": 1}),
    )
    .await;
    for needle in [
        "src/main.rs-1-fn main() {",
        "src/main.rs:2:    println!(\"needle\");",
        "src/main.rs-3-    let x = 1;",
    ] {
        assert!(
            context.content.contains(needle),
            "missing {needle}\n{}",
            context.content
        );
    }
    let c_zero = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "println!", "path": "src/main.rs", "-A": 2, "-B": 2, "-C": 0}),
    )
    .await;
    assert!(
        !c_zero.content.contains("src/main.rs-1-fn"),
        "{}",
        c_zero.content
    );
    assert!(
        !c_zero.content.contains("src/main.rs-3-"),
        "{}",
        c_zero.content
    );

    let globbed = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "glob": "*.rs"}),
    )
    .await;
    assert!(
        globbed.content.contains("src/main.rs:2:"),
        "{}",
        globbed.content
    );
    assert!(
        globbed.content.contains("src/lib.rs:1:"),
        "{}",
        globbed.content
    );
    assert!(
        !globbed.content.contains("sub/beta.txt"),
        "{}",
        globbed.content
    );

    let typed = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "type": "rust"}),
    )
    .await;
    assert!(
        typed.content.contains("src/main.rs:2:"),
        "{}",
        typed.content
    );
    assert!(!typed.content.contains("sub/beta.txt"), "{}", typed.content);
    let unknown_type = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "type": "nope"}),
    )
    .await;
    assert!(unknown_type.is_error, "{}", unknown_type.content);
    assert!(
        unknown_type.content.contains("nope"),
        "{}",
        unknown_type.content
    );

    let sub = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "path": "src"}),
    )
    .await;
    assert!(sub.content.contains("src/main.rs:2:"), "{}", sub.content);
    assert!(!sub.content.contains("sub/beta.txt"), "{}", sub.content);

    let bad_regex = grep(&sched, &registry, &ctx, json!({"pattern": "("})).await;
    assert!(bad_regex.is_error && bad_regex.content.contains("invalid regex"));
    let negative = grep(&sched, &registry, &ctx, json!({"pattern": "x", "-A": -1})).await;
    assert!(
        negative.is_error && negative.content.contains("non-negative"),
        "{}",
        negative.content
    );
    let no_match = grep(&sched, &registry, &ctx, json!({"pattern": "zzzz"})).await;
    assert!(
        no_match.content.contains("No non-sensitive matches found"),
        "{}",
        no_match.content
    );
    // The filtered notice is reported without correlating to the pattern (no
    // sensitive-file content oracle).
    assert!(
        no_match
            .content
            .contains("Filtered 1 sensitive file(s): .env"),
        "{}",
        no_match.content
    );
}

#[tokio::test]
async fn grep_modes_and_pagination() {
    let dir = fixture();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let files = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "output_mode": "files_with_matches"}),
    )
    .await;
    assert!(!files.is_error, "{}", files.content);
    let order = ["src/main.rs", "sub/beta.txt", "multiline.txt", "src/lib.rs"];
    let body: Vec<&str> = files
        .content
        .lines()
        .filter(|line| order.contains(line))
        .collect();
    assert_eq!(body, order, "{}", files.content);

    let limited_files = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "output_mode": "files_with_matches", "head_limit": 2}),
    )
    .await;
    assert!(
        limited_files
            .content
            .contains("Results truncated to 2 lines (total: 4)"),
        "{}",
        limited_files.content
    );
    assert!(
        limited_files.content.contains("Use offset=2 to see more."),
        "{}",
        limited_files.content
    );
    assert!(limited_files.content.contains("src/main.rs"));
    assert!(limited_files.content.contains("sub/beta.txt"));
    assert!(!limited_files.content.contains("src/lib.rs"));
    let second_page = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "output_mode": "files_with_matches", "head_limit": 2, "offset": 2}),
    )
    .await;
    assert!(second_page.content.contains("multiline.txt"));
    assert!(second_page.content.contains("src/lib.rs"));
    assert!(
        !second_page.content.contains("Results truncated"),
        "{}",
        second_page.content
    );

    let counts = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "output_mode": "count_matches"}),
    )
    .await;
    assert!(!counts.is_error, "{}", counts.content);
    assert!(
        counts
            .content
            .starts_with("Found 5 total non-sensitive occurrences across 4 files."),
        "{}",
        counts.content
    );
    assert!(
        counts.content.contains("src/lib.rs:2"),
        "{}",
        counts.content
    );
    assert!(
        counts.content.contains("src/main.rs:1"),
        "{}",
        counts.content
    );

    let counts_limited = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "output_mode": "count_matches", "head_limit": 1}),
    )
    .await;
    assert!(
        counts_limited
            .content
            .contains("Results truncated to 1 lines"),
        "{}",
        counts_limited.content
    );
    assert!(
        counts_limited
            .content
            .contains("Found 5 total non-sensitive occurrences across 4 files.")
    );

    let page1 = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "head_limit": 2}),
    )
    .await;
    assert!(
        page1
            .content
            .contains("Results truncated to 2 lines (total: 5). Use offset=2 to see more."),
        "{}",
        page1.content
    );
    let page2 = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "head_limit": 2, "offset": 2}),
    )
    .await;
    assert!(
        page2.content.contains("Use offset=4 to see more."),
        "{}",
        page2.content
    );
    let page3 = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "head_limit": 2, "offset": 4}),
    )
    .await;
    assert!(
        page3.content.contains("sub/beta.txt:2:needle in txt"),
        "{}",
        page3.content
    );
    assert!(
        !page3.content.contains("Results truncated"),
        "{}",
        page3.content
    );
    let unlimited = grep(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "needle", "head_limit": 0}),
    )
    .await;
    let unlimited_lines: Vec<&str> = unlimited
        .content
        .lines()
        .filter(|line| !line.starts_with("Filtered "))
        .collect();
    assert_eq!(unlimited_lines.len(), 5, "{}", unlimited.content);
    assert!(
        !unlimited.content.contains("Results truncated"),
        "{}",
        unlimited.content
    );
}
