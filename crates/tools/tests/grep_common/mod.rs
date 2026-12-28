//! Shared Grep test fixtures and helpers.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::{Registry, Scheduler, builtins};
use serde_json::Value;

pub fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

pub async fn grep(
    sched: &Scheduler,
    registry: &Arc<Registry>,
    ctx: &ToolContext,
    args: Value,
) -> omnicode_tools::ToolResult {
    sched
        .run_one(
            registry,
            &CallRequest {
                call_id: "g".into(),
                name: "Grep".into(),
                args,
            },
            ctx,
        )
        .await
}

pub fn set_mtime(path: &std::path::Path, secs: u64) {
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

pub fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::create_dir_all(root.join("ignored")).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(
        root.join("src/main.rs"),
        "fn main() {\n    println!(\"needle\");\n    let x = 1;\n}\n",
    )
    .unwrap();
    std::fs::write(
        root.join("src/lib.rs"),
        "// needle in lib\npub fn helper() {}\n\npub fn second() {}\n\n// needle again\n",
    )
    .unwrap();
    std::fs::write(root.join("sub/beta.txt"), "nothing here\nneedle in txt\n").unwrap();
    std::fs::write(root.join("visible.txt"), "Needle uppercase\n").unwrap();
    std::fs::write(root.join("ignored/skip.rs"), "needle ignored\n").unwrap();
    std::fs::write(root.join(".env"), "SECRET=needle\n").unwrap();
    std::fs::write(root.join(".env.example"), "KEY=\n").unwrap();
    std::fs::write(root.join(".git/config"), "[core]\nneedle\n").unwrap();
    std::fs::write(root.join("ignore_by_dot_ignore.txt"), "needle\n").unwrap();
    std::fs::write(root.join(".ignore"), "ignore_by_dot_ignore.txt\n").unwrap();
    std::fs::write(root.join("ignore_by_rgignore.txt"), "needle\n").unwrap();
    std::fs::write(root.join(".rgignore"), "ignore_by_rgignore.txt\n").unwrap();
    std::fs::write(root.join(".gitignore"), "ignored/\n").unwrap();
    std::fs::write(root.join("multiline.txt"), "start\nneedle\nend\n").unwrap();
    set_mtime(&root.join("src/main.rs"), 300);
    set_mtime(&root.join("src/lib.rs"), 100);
    set_mtime(&root.join("sub/beta.txt"), 200);
    set_mtime(&root.join("multiline.txt"), 150);
    dir
}
