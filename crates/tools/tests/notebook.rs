//! NotebookEdit tests (spec 0021e): read/insert/replace/delete, JSON
//! preservation, ids, validation errors and sensitive refusal.

use std::sync::Arc;

use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::{Registry, Scheduler, builtins};
use serde_json::{Value, json};

fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

async fn notebook(
    sched: &Scheduler,
    registry: &Arc<Registry>,
    ctx: &ToolContext,
    args: Value,
) -> omnicode_tools::ToolResult {
    sched
        .run_one(
            registry,
            &CallRequest {
                call_id: "n".into(),
                name: "NotebookEdit".into(),
                args,
            },
            ctx,
        )
        .await
}

fn fixture(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("demo.ipynb");
    let doc = json!({
        "nbformat": 4,
        "nbformat_minor": 5,
        "metadata": {"kernelspec": {"name": "python3"}, "custom": {"keep": true}},
        "custom_top": "keep",
        "cells": [
            {
                "cell_type": "markdown",
                "id": "md1",
                "metadata": {"tags": ["a"]},
                "source": ["# Title\n", "Intro"]
            },
            {
                "cell_type": "code",
                "id": "code1",
                "execution_count": 3,
                "outputs": [{"output_type": "stream", "text": "hi"}],
                "metadata": {},
                "source": "print('hi')\n",
                "custom_cell": "keep"
            }
        ]
    });
    std::fs::write(&path, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    path
}

#[tokio::test]
async fn notebook_read_insert_replace_delete_preserves_json() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path());
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let read = notebook(
        &sched,
        &registry,
        &ctx,
        json!({"action": "read", "path": "demo.ipynb"}),
    )
    .await;
    assert!(!read.is_error, "{}", read.content);
    for needle in [
        "nbformat: 4.5",
        "cells: 2",
        "--- cell 0 [markdown] id=md1 ---",
        "# Title",
        "--- cell 1 [code] id=code1 ---",
        "print('hi')",
    ] {
        assert!(
            read.content.contains(needle),
            "missing {needle}\n{}",
            read.content
        );
    }

    let inserted = notebook(
        &sched,
        &registry,
        &ctx,
        json!({
            "action": "insert",
            "path": "demo.ipynb",
            "index": 1,
            "cell_type": "code",
            "source": "x = 1\n"
        }),
    )
    .await;
    assert!(!inserted.is_error, "{}", inserted.content);
    assert_eq!(inserted.content, "Inserted cell at index 1.");
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(doc["cells"].as_array().unwrap().len(), 3);
    assert_eq!(doc["metadata"]["custom"]["keep"], true);
    assert_eq!(doc["custom_top"], "keep");
    assert_eq!(doc["cells"][1]["cell_type"], "code");
    assert_eq!(doc["cells"][1]["source"], "x = 1\n");
    assert!(doc["cells"][1]["execution_count"].is_null());
    assert_eq!(doc["cells"][1]["outputs"], json!([]));
    assert_eq!(doc["cells"][2]["custom_cell"], "keep");
    assert_eq!(doc["cells"][2]["execution_count"], 3);

    let replaced = notebook(
        &sched,
        &registry,
        &ctx,
        json!({
            "action": "replace",
            "path": "demo.ipynb",
            "cell_id": "code1",
            "cell_type": "markdown",
            "source": "print('bye')\n"
        }),
    )
    .await;
    assert!(!replaced.is_error, "{}", replaced.content);
    assert!(
        replaced.content.contains("Replaced cell at index 2."),
        "{}",
        replaced.content
    );
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let cell = &doc["cells"][2];
    assert_eq!(cell["cell_type"], "markdown");
    assert_eq!(cell["source"], "print('bye')\n");
    assert!(cell.get("outputs").is_none());
    assert!(cell.get("execution_count").is_none());
    assert_eq!(cell["custom_cell"], "keep");
    assert_eq!(cell["id"], "code1");

    let deleted = notebook(
        &sched,
        &registry,
        &ctx,
        json!({"action": "delete", "path": "demo.ipynb", "index": 0}),
    )
    .await;
    assert!(!deleted.is_error, "{}", deleted.content);
    assert_eq!(deleted.content, "Deleted cell at index 0.");
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(doc["cells"].as_array().unwrap().len(), 2);
    assert_eq!(doc["cells"][0]["source"], "x = 1\n");
}

#[tokio::test]
async fn notebook_validation_errors_and_sensitive_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path());
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    for (args, needle) in [
        (
            json!({"action": "insert", "path": "demo.ipynb", "cell_type": "code"}),
            "insert requires source",
        ),
        (
            json!({"action": "insert", "path": "demo.ipynb", "source": "x"}),
            "insert requires cell_type",
        ),
        (
            json!({"action": "insert", "path": "demo.ipynb", "source": "x", "cell_type": "bogus"}),
            "cell_type",
        ),
        (
            json!({"action": "insert", "path": "demo.ipynb", "index": 99, "cell_type": "code", "source": "x"}),
            "out of range",
        ),
        (
            json!({"action": "replace", "path": "demo.ipynb", "index": 0}),
            "replace requires source or cell_type",
        ),
        (
            json!({"action": "replace", "path": "demo.ipynb", "cell_type": "markdown"}),
            "replace requires index",
        ),
        (
            json!({"action": "replace", "path": "demo.ipynb", "cell_id": "nope", "source": "x"}),
            "not found",
        ),
        (
            json!({"action": "delete", "path": "demo.ipynb", "index": 99}),
            "out of range",
        ),
        (json!({"action": "bogus", "path": "demo.ipynb"}), "action"),
        (
            json!({"action": "read", "path": "missing.ipynb"}),
            "does not exist",
        ),
    ] {
        let res = notebook(&sched, &registry, &ctx, args).await;
        assert!(
            res.is_error && res.content.contains(needle),
            "{}",
            res.content
        );
    }

    let bad_json = dir.path().join("bad.ipynb");
    std::fs::write(&bad_json, "{ not json").unwrap();
    let res = notebook(
        &sched,
        &registry,
        &ctx,
        json!({"action": "read", "path": "bad.ipynb"}),
    )
    .await;
    assert!(
        res.is_error && res.content.contains("Invalid notebook JSON"),
        "{}",
        res.content
    );

    let bad_version = dir.path().join("v3.ipynb");
    std::fs::write(
        &bad_version,
        r#"{"nbformat":3,"nbformat_minor":0,"metadata":{},"cells":[]}"#,
    )
    .unwrap();
    let res = notebook(
        &sched,
        &registry,
        &ctx,
        json!({"action": "read", "path": "v3.ipynb"}),
    )
    .await;
    assert!(
        res.is_error && res.content.contains("nbformat must be 4"),
        "{}",
        res.content
    );

    std::fs::write(dir.path().join(".env"), "{}").unwrap();
    let sensitive = notebook(
        &sched,
        &registry,
        &ctx,
        json!({"action": "read", "path": ".env"}),
    )
    .await;
    assert!(
        sensitive.is_error && sensitive.content.contains("sensitive-file pattern"),
        "{}",
        sensitive.content
    );
    assert!(std::fs::read_to_string(&path).is_ok());
}
