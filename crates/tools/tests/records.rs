//! ArtifactRecord and SourceRecord tests (spec 0021e).

use std::sync::Arc;

use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::{Registry, Scheduler, builtins};
use serde_json::{Value, json};

fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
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
                call_id: "rec-call".into(),
                name: name.into(),
                args,
            },
            ctx,
        )
        .await
}

fn session_ctx(dir: &std::path::Path, session_dir: &std::path::Path) -> ToolContext {
    let mut ctx = ToolContext::new(dir);
    ctx.session_id = "sess-1".into();
    ctx.turn_id = 7;
    ctx.tool_call_id = "rec-call".into();
    ctx.facts.insert(
        "session_dir".into(),
        json!(session_dir.display().to_string()),
    );
    ctx
}

#[tokio::test]
async fn artifact_record_saves_bounded_content_hash_and_event_note() {
    let dir = tempfile::tempdir().unwrap();
    let session = dir.path().join("session");
    let ctx = session_ctx(dir.path(), &session);
    let sched = Scheduler::new();
    let registry = registry();

    let res = run(
        &sched,
        &registry,
        &ctx,
        "ArtifactRecord",
        json!({
            "name": "notes.md",
            "content": "abcdefghij",
            "media_type": "text/markdown",
            "note": "from analysis",
            "max_chars": 4
        }),
    )
    .await;
    assert!(!res.is_error, "{}", res.content);
    let output: Value = serde_json::from_str(&res.content).unwrap();
    let path = output["path"].as_str().unwrap();
    assert!(path.starts_with("artifacts/artifact-"), "{path}");
    let record = &output["record"];
    assert_eq!(record["kind"], "artifact");
    assert_eq!(record["name"], "notes.md");
    assert_eq!(record["mediaType"], "text/markdown");
    assert_eq!(record["note"], "from analysis");
    assert_eq!(record["storedChars"], 4);
    assert_eq!(record["originalChars"], 10);
    assert_eq!(record["truncated"], true);
    assert_eq!(record["originalSha256"].as_str().unwrap().len(), 64);
    assert_eq!(record["storedSha256"].as_str().unwrap().len(), 64);
    assert_eq!(record["provenance"]["sessionId"], "sess-1");
    assert_eq!(record["provenance"]["agentId"], "main");
    assert_eq!(record["provenance"]["toolCallId"], "rec-call");
    assert_eq!(record["provenance"]["turnId"], 7);
    assert_eq!(record["provenance"]["origin"], "agent-tool");
    let note: Value = serde_json::from_str(res.note.as_deref().unwrap()).unwrap();
    assert_eq!(note["kind"], "record_saved");
    assert_eq!(note["record"]["id"], record["id"]);

    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(session.join(path)).unwrap()).unwrap();
    assert_eq!(file["content"], "abcd");
    assert_eq!(file["record"]["id"], record["id"]);
    assert_eq!(res.metadata.unwrap()["path"], path);

    for (args, needle) in [
        (json!({"name": " ", "content": "x"}), "Record name must be"),
        (
            json!({"name": "a", "content": "x", "media_type": "bad"}),
            "media_type",
        ),
        (
            json!({"name": "a", "content": "x", "note": "n".repeat(1001)}),
            "Record note",
        ),
        (
            json!({"name": "a", "content": "x", "max_chars": 0}),
            "positive",
        ),
    ] {
        let bad = run(&sched, &registry, &ctx, "ArtifactRecord", args).await;
        assert!(
            bad.is_error && bad.content.contains(needle),
            "{}",
            bad.content
        );
    }
}

#[tokio::test]
async fn source_record_excerpts_lines_and_validates_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let session = dir.path().join("session");
    std::fs::write(dir.path().join("code.rs"), "l1\nl2\nl3\nl4\nl5\n").unwrap();
    let ctx = session_ctx(dir.path(), &session);
    let sched = Scheduler::new();
    let registry = registry();

    let res = run(
        &sched,
        &registry,
        &ctx,
        "SourceRecord",
        json!({"path": "code.rs", "start_line": 2, "end_line": 4, "note": "excerpt"}),
    )
    .await;
    assert!(!res.is_error, "{}", res.content);
    let output: Value = serde_json::from_str(&res.content).unwrap();
    let path = output["path"].as_str().unwrap();
    assert!(path.starts_with("sources/source-"), "{path}");
    let record = &output["record"];
    assert_eq!(record["kind"], "source");
    assert_eq!(record["name"], "code.rs");
    assert_eq!(record["note"], "excerpt");
    assert_eq!(record["source"]["startLine"], 2);
    assert_eq!(record["source"]["endLine"], 4);
    assert_eq!(record["source"]["totalLines"], 5);
    assert_eq!(record["storedChars"], "l2\nl3\nl4".len());
    assert!(!record["source"]["path"].as_str().unwrap().is_empty());
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(session.join(path)).unwrap()).unwrap();
    assert_eq!(file["content"], "l2\nl3\nl4");

    let defaults = run(
        &sched,
        &registry,
        &ctx,
        "SourceRecord",
        json!({"path": "code.rs"}),
    )
    .await;
    let output: Value = serde_json::from_str(&defaults.content).unwrap();
    assert_eq!(output["record"]["source"]["startLine"], 1);
    assert_eq!(output["record"]["source"]["endLine"], 5);
    let default_path = output["path"].as_str().unwrap();
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(session.join(default_path)).unwrap())
            .unwrap();
    assert_eq!(file["content"], "l1\nl2\nl3\nl4\nl5");

    for (args, needle) in [
        (
            json!({"path": "code.rs", "start_line": 4, "end_line": 2}),
            "end_line must be >= start_line",
        ),
        (json!({"path": "code.rs", "start_line": 9}), "past the end"),
        (json!({"path": "missing.rs"}), "does not exist"),
        (json!({"path": "code.rs", "start_line": 0}), "positive"),
    ] {
        let bad = run(&sched, &registry, &ctx, "SourceRecord", args).await;
        assert!(
            bad.is_error && bad.content.contains(needle),
            "{}",
            bad.content
        );
    }

    std::fs::write(dir.path().join(".env"), "SECRET=1\n").unwrap();
    let sensitive = run(
        &sched,
        &registry,
        &ctx,
        "SourceRecord",
        json!({"path": ".env"}),
    )
    .await;
    assert!(
        sensitive.is_error && sensitive.content.contains("sensitive-file pattern"),
        "{}",
        sensitive.content
    );
}
