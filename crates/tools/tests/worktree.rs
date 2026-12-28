//! WorktreeList/Create/Remove tests (spec 0021e) against a temp git repo.

use std::process::Command;
use std::sync::Arc;

use omnicode_tools::contract::{CallRequest, SideEffect, ToolContext};
use omnicode_tools::{Registry, Scheduler, builtins};
use serde_json::{Value, json};

fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

fn git(dir: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "Omni")
        .env("GIT_AUTHOR_EMAIL", "omni@example.com")
        .env("GIT_COMMITTER_NAME", "Omni")
        .env("GIT_COMMITTER_EMAIL", "omni@example.com")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap()
}

fn init_repo(dir: &std::path::Path) {
    assert!(git(dir, &["init", "-q"]).status.success());
    std::fs::write(dir.join("a.txt"), "hi\n").unwrap();
    assert!(git(dir, &["add", "."]).status.success());
    assert!(git(dir, &["commit", "-qm", "init"]).status.success());
}

async fn run(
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
                call_id: "w".into(),
                name: name.into(),
                args,
            },
            ctx,
        )
        .await
}

#[tokio::test]
async fn worktree_list_create_remove_and_validation() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    init_repo(&repo);
    std::fs::create_dir_all(repo.join(".worktrees")).unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(&repo);
    assert_eq!(
        registry.resolve("WorktreeCreate").unwrap().meta.side_effect,
        SideEffect::External
    );
    assert_eq!(
        registry.resolve("WorktreeRemove").unwrap().meta.side_effect,
        SideEffect::External
    );

    let list = run(&sched, &registry, &ctx, "WorktreeList", json!({})).await;
    assert!(!list.is_error, "{}", list.content);
    let parsed: Value = serde_json::from_str(&list.content).unwrap();
    assert_eq!(
        parsed["repository"],
        repo.canonicalize().unwrap().display().to_string()
    );
    let main_path = parsed["worktrees"][0]["path"].as_str().unwrap();
    assert_eq!(
        std::path::Path::new(main_path).canonicalize().unwrap(),
        repo.canonicalize().unwrap()
    );
    assert_eq!(parsed["worktrees"][0]["bare"], false);

    let target = repo.join(".worktrees/feature");
    let created = run(
        &sched,
        &registry,
        &ctx,
        "WorktreeCreate",
        json!({"branch": "feature", "path": target.display().to_string()}),
    )
    .await;
    assert!(!created.is_error, "{}", created.content);
    assert!(
        created.content.starts_with(&format!(
            "Created worktree {} on branch feature.",
            target.display()
        )),
        "{}",
        created.content
    );
    assert!(target.join("a.txt").is_file());

    let list = run(&sched, &registry, &ctx, "WorktreeList", json!({})).await;
    let parsed: Value = serde_json::from_str(&list.content).unwrap();
    assert_eq!(parsed["worktrees"].as_array().unwrap().len(), 2);
    assert!(parsed["worktrees"][1]["branch"] == "feature");

    // Existing path and invalid branch/path validation.
    let exists = run(
        &sched,
        &registry,
        &ctx,
        "WorktreeCreate",
        json!({"branch": "other", "path": target.display().to_string()}),
    )
    .await;
    assert!(
        exists.is_error && exists.content.contains("already exists"),
        "{}",
        exists.content
    );
    for (branch, needle) in [
        ("-bad", "must not start with"),
        ("a..b", "invalid sequence"),
        ("bad name", "character git rejects"),
    ] {
        let bad = run(
            &sched,
            &registry,
            &ctx,
            "WorktreeCreate",
            json!({"branch": branch, "path": repo.join(".worktrees/nope").display().to_string()}),
        )
        .await;
        assert!(
            bad.is_error && bad.content.contains(needle),
            "{}",
            bad.content
        );
    }
    let outside = tempfile::tempdir().unwrap();
    let outside_target = outside.path().join("wt");
    let out = run(
        &sched,
        &registry,
        &ctx,
        "WorktreeCreate",
        json!({"branch": "outside", "path": outside_target.display().to_string()}),
    )
    .await;
    assert!(
        out.is_error && out.content.contains("must be inside repository"),
        "{}",
        out.content
    );

    // Dirty worktree removal is refused; clean removal succeeds.
    std::fs::write(target.join("dirty.txt"), "dirty").unwrap();
    let dirty = run(
        &sched,
        &registry,
        &ctx,
        "WorktreeRemove",
        json!({"path": target.display().to_string()}),
    )
    .await;
    assert!(
        dirty.is_error && dirty.content.contains("Refusing to remove dirty worktree"),
        "{}",
        dirty.content
    );
    std::fs::remove_file(target.join("dirty.txt")).unwrap();
    let removed = run(
        &sched,
        &registry,
        &ctx,
        "WorktreeRemove",
        json!({"path": target.display().to_string()}),
    )
    .await;
    assert!(!removed.is_error, "{}", removed.content);
    assert!(
        removed.content.starts_with("Removed worktree "),
        "{}",
        removed.content
    );
    assert!(!target.exists());

    let main = run(
        &sched,
        &registry,
        &ctx,
        "WorktreeRemove",
        json!({"path": repo.display().to_string()}),
    )
    .await;
    assert!(
        main.is_error && main.content.contains("main worktree"),
        "{}",
        main.content
    );
    let unregistered = run(
        &sched,
        &registry,
        &ctx,
        "WorktreeRemove",
        json!({"path": repo.join(".worktrees/missing").display().to_string()}),
    )
    .await;
    assert!(
        unregistered.is_error && unregistered.content.contains("Not a registered worktree"),
        "{}",
        unregistered.content
    );

    let not_repo = tempfile::tempdir().unwrap();
    let ctx = ToolContext::new(not_repo.path());
    let err = run(&sched, &registry, &ctx, "WorktreeList", json!({})).await;
    assert!(
        err.is_error && err.content.contains("not a git repository"),
        "{}",
        err.content
    );
}
