//! Glob acceptance tests (spec 0021b): patterns, braces, mtimes, ignore rules,
//! pagination, sensitive filtering, complete-path char pages and spill.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::{Registry, Scheduler, builtins};
use serde_json::{Value, json};

fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

async fn glob(
    sched: &Scheduler,
    registry: &Arc<Registry>,
    ctx: &ToolContext,
    args: Value,
) -> omnicode_tools::ToolResult {
    sched
        .run_one(
            registry,
            &CallRequest {
                call_id: "gl".into(),
                name: "Glob".into(),
                args,
            },
            ctx,
        )
        .await
}

fn set_mtime(path: &std::path::Path, secs: u64) {
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::create_dir_all(root.join("ignored")).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    for (name, mtime) in [
        ("a.rs", 100u64),
        ("b.rs", 300),
        ("c.txt", 200),
        (".hidden.txt", 150),
        ("sub/d.rs", 400),
        ("ignored/skip.rs", 500),
        ("ignore_by_dot_ignore.txt", 50),
        ("ignore_by_rgignore.txt", 60),
        (".env", 900),
    ] {
        let path = root.join(name);
        std::fs::write(&path, "x\n").unwrap();
        set_mtime(&path, mtime);
    }
    std::fs::write(root.join(".gitignore"), "ignored/\n").unwrap();
    std::fs::write(root.join(".ignore"), "ignore_by_dot_ignore.txt\n").unwrap();
    std::fs::write(root.join(".rgignore"), "ignore_by_rgignore.txt\n").unwrap();
    std::fs::write(root.join(".git/config"), "[core]\n").unwrap();
    dir
}

fn path_lines(output: &str) -> Vec<&str> {
    output
        .lines()
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("Showing matches ")
                && !line.starts_with("Character limit")
                && !line.starts_with("Continue with ")
                && !line.starts_with("To remove ")
                && !line.starts_with("[full output ")
                && !line.starts_with("Filtered ")
                && !line.starts_with("Found ")
                && !line.starts_with("Glob timed out")
                && !line.starts_with("No more matches")
                && !line.starts_with("No matches collected")
                && !line.starts_with("No non-sensitive matches")
                && !line.starts_with("(no matches)")
        })
        .collect()
}

#[tokio::test]
async fn glob_patterns_braces_mtime_and_hidden() {
    let dir = fixture();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let rs = glob(&sched, &registry, &ctx, json!({"pattern": "**/*.rs"})).await;
    assert!(!rs.is_error, "{}", rs.content);
    assert_eq!(rs.content, "sub/d.rs\nb.rs\na.rs", "{}", rs.content);
    assert!(rs.content.find("sub/d.rs") < rs.content.find("b.rs"));
    assert!(rs.content.find("b.rs") < rs.content.find("a.rs"));

    let braces = glob(&sched, &registry, &ctx, json!({"pattern": "**/*.{rs,txt}"})).await;
    assert!(!braces.is_error, "{}", braces.content);
    for wanted in ["sub/d.rs", "b.rs", "c.txt", ".hidden.txt", "a.rs"] {
        assert!(
            braces.content.contains(wanted),
            "missing {wanted}\n{}",
            braces.content
        );
    }
    assert!(
        !braces.content.contains("ignored/skip.rs"),
        "{}",
        braces.content
    );
    assert!(!braces.content.contains(".env"), "{}", braces.content);
    assert!(
        !braces.content.contains(".git/config"),
        "{}",
        braces.content
    );
    let order = ["sub/d.rs", "b.rs", "c.txt", ".hidden.txt", "a.rs"];
    let positions: Vec<usize> = order
        .iter()
        .map(|p| braces.content.find(p).unwrap())
        .collect();
    assert!(
        positions.windows(2).all(|w| w[0] < w[1]),
        "{}",
        braces.content
    );

    let root_only = glob(&sched, &registry, &ctx, json!({"pattern": "*.rs"})).await;
    assert!(root_only.content.contains("a.rs"), "{}", root_only.content);
    assert!(root_only.content.contains("b.rs"), "{}", root_only.content);
    assert!(
        root_only.content.contains("sub/d.rs"),
        "{}",
        root_only.content
    );
}

#[tokio::test]
async fn glob_pagination_ignore_rules_and_sensitive_filter() {
    let dir = fixture();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let page1 = glob(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "**/*.{rs,txt}", "head_limit": 2}),
    )
    .await;
    assert!(
        page1.content.contains("Showing matches 1–2 of 5."),
        "{}",
        page1.content
    );
    assert!(
        page1
            .content
            .contains("Continue with the same search arguments and offset=2."),
        "{}",
        page1.content
    );
    assert!(
        page1
            .content
            .contains("To remove the match-count limit, omit offset and use head_limit=0.")
    );
    let p1 = path_lines(&page1.content);
    assert_eq!(p1, vec!["sub/d.rs", "b.rs"], "{}", page1.content);
    assert!(page1.truncated);

    let page2 = glob(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "**/*.{rs,txt}", "head_limit": 2, "offset": 2}),
    )
    .await;
    let p2 = path_lines(&page2.content);
    assert_eq!(p2, vec!["c.txt", ".hidden.txt"], "{}", page2.content);
    assert!(
        page2.content.contains("Showing matches 3–4 of 5."),
        "{}",
        page2.content
    );

    let past = glob(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "**/*.{rs,txt}", "offset": 100}),
    )
    .await;
    assert!(
        past.content
            .contains("No more matches at offset=100 in the current result set (5 matches)."),
        "{}",
        past.content
    );

    let default = glob(&sched, &registry, &ctx, json!({"pattern": "**/*.{rs,txt}"})).await;
    for skipped in [
        "ignored/skip.rs",
        "ignore_by_dot_ignore.txt",
        "ignore_by_rgignore.txt",
    ] {
        assert!(!default.content.contains(skipped), "{}", default.content);
    }
    let included = glob(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "**/*.{rs,txt}", "include_ignored": true}),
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
    assert!(!included.content.contains(".env"), "{}", included.content);
    assert!(
        !included.content.contains(".git/config"),
        "{}",
        included.content
    );

    let sensitive_note = glob(&sched, &registry, &ctx, json!({"pattern": "**/*"})).await;
    assert!(
        sensitive_note
            .content
            .contains("Filtered 1 sensitive file(s)."),
        "{}",
        sensitive_note.content
    );
    assert!(!path_lines(&sensitive_note.content).contains(&".env"));
}

#[tokio::test]
async fn glob_char_limit_pages_complete_paths_and_spills() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("big");
    std::fs::create_dir_all(&root).unwrap();
    let total = 500usize;
    for i in 0..total {
        let name = format!("file_{i:04}_{}.txt", "x".repeat(60));
        std::fs::write(root.join(&name), "x").unwrap();
    }
    let spill_dir = tempfile::tempdir().unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path()).with_spill_dir(spill_dir.path());

    let first = glob(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "big/*.txt", "head_limit": 0}),
    )
    .await;
    assert!(!first.is_error, "{}", first.content);
    assert!(
        first
            .content
            .contains("Character limit reached; only complete paths are returned."),
        "{}",
        first.content
    );
    assert!(
        first.content.contains("Showing matches 1–"),
        "{}",
        first.content
    );
    let spill = first.spill.as_ref().expect("huge page spills");
    let spilled = std::fs::read_to_string(&spill.path).unwrap();
    assert_eq!(spilled.lines().count(), total);
    assert!(
        first
            .content
            .contains(&format!("[full output saved to {}]", spill.path))
    );
    let next = first
        .content
        .split("offset=")
        .nth(1)
        .and_then(|rest| rest.split('.').next())
        .and_then(|n| n.parse::<usize>().ok())
        .expect("continuation offset");
    let page_paths = path_lines(&first.content);
    assert!(!page_paths.is_empty());
    assert_eq!(
        next,
        page_paths.len(),
        "offset advances by complete paths only"
    );
    for rel in &page_paths {
        assert!(
            dir.path().join(rel).is_file(),
            "incomplete path in page: {rel}"
        );
    }
    assert!(first.truncated);

    let second = glob(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "big/*.txt", "head_limit": 0, "offset": next}),
    )
    .await;
    assert!(!second.is_error, "{}", second.content);
    let rest = path_lines(&second.content);
    assert_eq!(rest.len(), total - next);
    assert!(
        !second.content.contains("Character limit reached"),
        "{}",
        second.content
    );
    for rel in &rest {
        assert!(dir.path().join(rel).is_file());
    }
}

#[tokio::test]
async fn glob_errors_and_no_matches() {
    let dir = fixture();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let none = glob(&sched, &registry, &ctx, json!({"pattern": "**/*.nope"})).await;
    assert_eq!(none.content, "(no matches)");
    let missing = glob(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "x", "path": "nope"}),
    )
    .await;
    assert!(
        missing.is_error && missing.content.contains("does not exist"),
        "{}",
        missing.content
    );
    let file = glob(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "x", "path": "a.rs"}),
    )
    .await;
    assert!(
        file.is_error && file.content.contains("not a directory"),
        "{}",
        file.content
    );
    let bad = glob(&sched, &registry, &ctx, json!({"pattern": "["})).await;
    assert!(
        bad.is_error && bad.content.contains("invalid glob"),
        "{}",
        bad.content
    );
    let negative = glob(
        &sched,
        &registry,
        &ctx,
        json!({"pattern": "*.rs", "offset": -1}),
    )
    .await;
    assert!(
        negative.is_error && negative.content.contains("non-negative"),
        "{}",
        negative.content
    );
}
