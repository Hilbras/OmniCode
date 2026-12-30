//! `Lsp` tool validation, path/sensitive guards and unavailable-port tests.

mod lsp_common;

use std::sync::{Arc, Mutex};

use lsp_common::*;
use omnicode_tools::builtins::lsp::LSP_PORT_UNAVAILABLE;
use omnicode_tools::contract::ToolContext;
use serde_json::json;

#[tokio::test]
async fn lsp_validation_errors_and_unavailable_port() {
    let (_port, ctx, dir) = ok_port();

    let invalid = run(&ctx, json!({})).await;
    assert!(invalid.is_error);
    assert!(
        invalid.content.contains("invalid arguments for 'Lsp'"),
        "{}",
        invalid.content
    );

    let tool = { registry().resolve("Lsp").unwrap().tool.clone() };
    let bad_op = tool
        .execute(json!({"operation": "rename", "path": "src/lib.rs"}), &ctx)
        .await;
    assert!(bad_op.is_error);
    assert!(
        bad_op
            .content
            .contains("operation must be one of diagnostics, hover, definition, references, document_symbols, workspace_symbols"),
        "{}",
        bad_op.content
    );

    let missing_path = tool
        .execute(json!({"operation": "diagnostics"}), &ctx)
        .await;
    assert!(
        missing_path.is_error && missing_path.content == "path is required for diagnostics.",
        "{}",
        missing_path.content
    );
    let missing_pos = tool
        .execute(json!({"operation": "hover", "path": "src/lib.rs"}), &ctx)
        .await;
    assert!(
        missing_pos.is_error && missing_pos.content == "line is required for hover.",
        "{}",
        missing_pos.content
    );
    let zero_line = tool
        .execute(
            json!({"operation": "hover", "path": "src/lib.rs", "line": 0, "character": 1}),
            &ctx,
        )
        .await;
    assert!(
        zero_line.is_error
            && zero_line
                .content
                .contains("line must be a positive integer"),
        "{}",
        zero_line.content
    );
    let bad_char = tool
        .execute(
            json!({"operation": "definition", "path": "src/lib.rs", "line": 1, "character": -2}),
            &ctx,
        )
        .await;
    assert!(
        bad_char.is_error
            && bad_char
                .content
                .contains("character must be a positive integer"),
        "{}",
        bad_char.content
    );
    for bad_timeout in [json!(50), json!(60001), json!("fast"), json!(-1)] {
        let res = tool
            .execute(
                json!({"operation": "document_symbols", "path": "src/lib.rs", "timeout_ms": bad_timeout}),
                &ctx,
            )
            .await;
        assert!(
            res.is_error
                && res
                    .content
                    .contains("timeout_ms must be an integer between 100 and 60000."),
            "{bad_timeout} -> {}",
            res.content
        );
    }
    let bad_query = tool
        .execute(json!({"operation": "workspace_symbols", "query": 7}), &ctx)
        .await;
    assert!(
        bad_query.is_error && bad_query.content == "query must be a string.",
        "{}",
        bad_query.content
    );
    let missing = tool
        .execute(json!({"operation": "diagnostics", "path": "nope.rs"}), &ctx)
        .await;
    assert!(
        missing.is_error && missing.content == "\"nope.rs\" does not exist.",
        "{}",
        missing.content
    );
    let dir_path = tool
        .execute(json!({"operation": "diagnostics", "path": "src"}), &ctx)
        .await;
    assert!(
        dir_path.is_error && dir_path.content == "\"src\" is not a file.",
        "{}",
        dir_path.content
    );
    let sensitive = tool
        .execute(json!({"operation": "diagnostics", "path": ".env"}), &ctx)
        .await;
    assert!(sensitive.is_error, "{}", sensitive.content);
    assert!(
        sensitive.content.contains("sensitive"),
        "{}",
        sensitive.content
    );

    let no_port = ToolContext::new(dir.path());
    let unavailable = tool
        .execute(
            json!({"operation": "diagnostics", "path": "src/lib.rs"}),
            &no_port,
        )
        .await;
    assert!(unavailable.is_error);
    assert_eq!(unavailable.content, LSP_PORT_UNAVAILABLE);

    let failing = ToolContext::new(dir.path()).with_lsp_port(Arc::new(FakePort {
        seen: Mutex::new(Vec::new()),
        response: Err("no language server is configured for .txt files".into()),
    }));
    std::fs::write(dir.path().join("notes.txt"), "hi\n").unwrap();
    let failed = tool
        .execute(
            json!({"operation": "diagnostics", "path": "notes.txt"}),
            &failing,
        )
        .await;
    assert!(failed.is_error);
    assert_eq!(
        failed.content,
        "no language server is configured for .txt files"
    );
}
