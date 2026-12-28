//! Tools acceptance tests: registry, builtins, scheduler dedupe, truncation, patch.

use std::sync::Arc;

use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::{Registry, Scheduler, builtins};
use serde_json::json;

fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

#[tokio::test]
async fn registry_lists_core_builtins() {
    let r = registry();
    for name in [
        "Read",
        "Write",
        "Edit",
        "ApplyPatch",
        "Glob",
        "Grep",
        "Bash",
        "TodoList",
        "TodoRead",
        "TodoWrite",
        "AskUserQuestion",
        "SelectTools",
        "RestoreFile",
    ] {
        assert!(r.resolve(name).is_some(), "missing builtin {name}");
    }
    assert!(r.resolve("read_file").is_some());
    let schema = r.provider_schema();
    assert!(schema.as_array().unwrap().len() >= 12);
}

#[tokio::test]
async fn read_write_edit_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ToolContext::new(dir.path());

    let w = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Write".into(),
                args: json!({"path": "a.txt", "content": "hello\nworld\n"}),
            },
            &ctx,
        )
        .await;
    assert!(!w.is_error, "{}", w.content);

    let rd = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "2".into(),
                name: "Read".into(),
                args: json!({"path": "a.txt", "line_offset": 2, "n_lines": 1}),
            },
            &ctx,
        )
        .await;
    assert!(rd.content.contains("2\tworld"), "{}", rd.content);

    let e = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "3".into(),
                name: "Edit".into(),
                args: json!({"path": "a.txt", "old_string": "world", "new_string": "there"}),
            },
            &ctx,
        )
        .await;
    assert!(!e.is_error, "{}", e.content);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "hello\nthere\n"
    );

    // ambiguous or missing old_string → model-visible error
    let bad = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "4".into(),
                name: "Edit".into(),
                args: json!({"path": "a.txt", "old_string": "nope", "new_string": "x"}),
            },
            &ctx,
        )
        .await;
    assert!(bad.is_error);
    assert!(bad.content.contains("not found"));
}

#[tokio::test]
async fn validation_errors_become_results_not_panics() {
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ToolContext::new(std::env::temp_dir());
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Read".into(),
                args: json!({}),
            },
            &ctx,
        )
        .await;
    assert!(res.is_error);
    assert!(res.content.contains("invalid arguments for 'Read'"));
    let unknown = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "2".into(),
                name: "Nope".into(),
                args: json!({}),
            },
            &ctx,
        )
        .await;
    assert!(unknown.is_error);
    assert!(unknown.content.contains("unknown tool"));
}

#[tokio::test]
async fn glob_and_grep_find_files_and_lines() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("alpha.rs"),
        "fn main() { println!(\"needle\"); }\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.path().join("sub")).unwrap();
    std::fs::write(dir.path().join("sub/beta.txt"), "nothing here\n").unwrap();
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ToolContext::new(dir.path());

    let g = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Glob".into(),
                args: json!({"pattern": "**/*.rs"}),
            },
            &ctx,
        )
        .await;
    assert_eq!(g.content.trim(), "alpha.rs");

    let gr = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "2".into(),
                name: "Grep".into(),
                args: json!({"pattern": "needle", "glob": "*.rs"}),
            },
            &ctx,
        )
        .await;
    assert!(gr.content.contains("alpha.rs:1:"), "{}", gr.content);
    assert!(gr.content.contains("needle"));

    let none = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "3".into(),
                name: "Grep".into(),
                args: json!({"pattern": "zzz"}),
            },
            &ctx,
        )
        .await;
    assert!(!none.is_error);
    assert_eq!(none.content, "(no matches)");
}

#[tokio::test]
async fn bash_runs_and_reports_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ToolContext::new(dir.path());
    let ok = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Bash".into(),
                args: json!({"command": "echo hi"}),
            },
            &ctx,
        )
        .await;
    assert!(!ok.is_error, "{}", ok.content);
    assert!(ok.content.contains("exit_code: 0"));
    assert!(ok.content.contains("hi"));
    let fail = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "2".into(),
                name: "Bash".into(),
                args: json!({"command": "exit 3"}),
            },
            &ctx,
        )
        .await;
    assert!(fail.is_error);
    assert!(fail.content.contains("exit_code: 3"));
}

#[tokio::test]
async fn apply_patch_add_update_delete() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("u.txt"), "one\ntwo\nthree\n").unwrap();
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ToolContext::new(dir.path());
    let patch = "*** Begin Patch\n*** Add File: new.txt\n+hello\n+new\n*** Update File: u.txt\n@@\n one\n-two\n+TWO\n three\n*** Delete File: u.txt\n*** End Patch";
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "ApplyPatch".into(),
                args: json!({"patch": patch}),
            },
            &ctx,
        )
        .await;
    assert!(!res.is_error, "{}", res.content);
    assert!(dir.path().join("new.txt").exists());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("new.txt")).unwrap(),
        "hello\nnew\n"
    );
    // u.txt was updated then deleted → gone
    assert!(!dir.path().join("u.txt").exists());
}

#[tokio::test]
async fn batch_dedupes_identical_calls() {
    let dir = tempfile::tempdir().unwrap();
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ToolContext::new(dir.path());
    let calls = vec![
        CallRequest {
            call_id: "a".into(),
            name: "Read".into(),
            args: json!({"path": "x.txt"}),
        },
        CallRequest {
            call_id: "b".into(),
            name: "Read".into(),
            args: json!({"path": "x.txt"}),
        },
        CallRequest {
            call_id: "c".into(),
            name: "Write".into(),
            args: json!({"path": "y.txt", "content": "z"}),
        },
    ];
    let out = sched.run_batch(r.clone(), calls, &ctx).await;
    assert_eq!(out.len(), 3);
    assert!(out[0].result.is_error); // file missing both times
    assert_eq!(out[1].result.content, out[0].result.content);
    assert!(!out[2].result.is_error);
}

#[test]
fn truncation_spills_full_output() {
    let dir = tempfile::tempdir().unwrap();
    let big = "line\n".repeat(5000);
    let (out, truncated, spill) = omnicode_tools::truncate(&big, 1000, Some(dir.path()));
    assert!(truncated);
    assert!(out.chars().count() <= 1000);
    let spill = spill.unwrap();
    assert_eq!(std::fs::read_to_string(&spill.path).unwrap(), big);
}

#[test]
fn spill_struct_is_reachable_from_contract() {
    let s = omnicode_tools::contract::Spill {
        path: "p".into(),
        total_chars: 1,
        hash: "h".into(),
    };
    assert_eq!(s.path, "p");
}
