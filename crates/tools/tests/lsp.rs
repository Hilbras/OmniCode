//! `Lsp` tool contract tests (spec 0021g): schema, operation dispatch with
//! zero-based conversion, and cancellation.

mod lsp_common;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lsp_common::*;
use omnicode_tools::ToolContext;
use omnicode_tools::builtins::lsp::{
    LSP_CANCELLED, LspTool, MAX_OUTPUT_BYTES, MAX_TIMEOUT_MS, MIN_TIMEOUT_MS,
};
use omnicode_tools::contract::{LspOperation, LspResult, SideEffect, Tool};
use serde_json::json;

#[test]
fn lsp_tool_metadata_and_registration() {
    let registry = registry();
    let entry = registry.resolve("Lsp").expect("Lsp registered");
    assert!(registry.resolve("lsp").is_some(), "alias resolves");
    let meta = &entry.meta;
    assert!(meta.read_only);
    assert!(meta.concurrent_safe);
    assert_eq!(meta.side_effect, SideEffect::None);
    assert_eq!(meta.max_output_bytes, Some(MAX_OUTPUT_BYTES));
    let operations = meta.parameters["properties"]["operation"]["enum"]
        .as_array()
        .unwrap();
    let names: Vec<&str> = operations.iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "diagnostics",
            "hover",
            "definition",
            "references",
            "document_symbols",
            "workspace_symbols"
        ]
    );
    assert_eq!(meta.parameters["required"], json!(["operation"]));
    assert_eq!(
        meta.parameters["properties"]["timeout_ms"]["minimum"],
        json!(MIN_TIMEOUT_MS)
    );
    assert_eq!(
        meta.parameters["properties"]["timeout_ms"]["maximum"],
        json!(MAX_TIMEOUT_MS)
    );
    assert!(
        LspTool::new()
            .meta()
            .description
            .contains("workspace_symbols")
    );
}

#[tokio::test]
async fn lsp_dispatch_converts_positions_and_maps_metadata() {
    let (port, ctx, dir) = ok_port();

    let diagnostics = run(
        &ctx,
        json!({"operation": "diagnostics", "path": "src/lib.rs"}),
    )
    .await;
    assert!(!diagnostics.is_error, "{}", diagnostics.content);
    assert_eq!(
        diagnostics.content,
        "Diagnostics for src/lib.rs (1):\n  1:1 error: fake [rust E1]"
    );
    assert_eq!(
        diagnostics.metadata,
        Some(json!({
            "operation": "diagnostics",
            "server": "rust",
            "language": "rust",
            "count": 1,
            "truncated": false
        }))
    );

    let hover = run(
        &ctx,
        json!({"operation": "hover", "path": "src/lib.rs", "line": 3, "character": 5}),
    )
    .await;
    assert!(!hover.is_error, "{}", hover.content);
    let definition = run(
        &ctx,
        json!({"operation": "definition", "path": "src/lib.rs", "line": 1, "character": 1}),
    )
    .await;
    assert!(!definition.is_error);
    let references = run(
        &ctx,
        json!({"operation": "references", "path": "src/lib.rs", "line": 2, "character": 2}),
    )
    .await;
    assert!(!references.is_error);
    let symbols = run(
        &ctx,
        json!({"operation": "document_symbols", "path": "src/lib.rs", "timeout_ms": 2500}),
    )
    .await;
    assert!(!symbols.is_error);
    let workspace = run(
        &ctx,
        json!({"operation": "workspace_symbols", "query": "  Widget  "}),
    )
    .await;
    assert!(!workspace.is_error);
    let workspace_path = run(
        &ctx,
        json!({"operation": "workspace_symbols", "path": "src/lib.rs"}),
    )
    .await;
    assert!(!workspace_path.is_error);

    let expected_path = PathBuf::from(dir.path()).join("src/lib.rs");
    let expected = expected_path.display().to_string();
    let seen = port.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 7);
    assert_eq!(seen[0].operation, LspOperation::Diagnostics);
    assert_eq!(seen[0].path.as_deref(), Some(expected.as_str()));
    assert_eq!(seen[0].line, None);
    assert_eq!(seen[0].character, None);
    assert_eq!(seen[0].query, None);
    assert_eq!(seen[0].timeout_ms, None);
    assert_eq!(seen[1].operation, LspOperation::Hover);
    assert_eq!((seen[1].line, seen[1].character), (Some(2), Some(4)));
    assert_eq!(seen[2].operation, LspOperation::Definition);
    assert_eq!((seen[2].line, seen[2].character), (Some(0), Some(0)));
    assert_eq!(seen[3].operation, LspOperation::References);
    assert_eq!((seen[3].line, seen[3].character), (Some(1), Some(1)));
    assert_eq!(seen[4].operation, LspOperation::DocumentSymbols);
    assert_eq!(seen[4].timeout_ms, Some(2500));
    assert_eq!(seen[5].operation, LspOperation::WorkspaceSymbols);
    assert_eq!(seen[5].path, None);
    assert_eq!(seen[5].query.as_deref(), Some("Widget"));
    assert_eq!(seen[6].operation, LspOperation::WorkspaceSymbols);
    assert_eq!(seen[6].path.as_deref(), Some(expected.as_str()));
    assert_eq!(seen[6].query.as_deref(), Some(""));

    // Truncated results propagate to metadata; errors stay errors.
    let truncated_ctx = ToolContext::new(dir.path()).with_lsp_port(Arc::new(FakePort {
        seen: Mutex::new(Vec::new()),
        response: Ok(LspResult {
            text: "Workspace symbols (201):".into(),
            server: "rust".into(),
            language: "rust".into(),
            count: 201,
            truncated: true,
        }),
    }));
    let truncated = run(
        &truncated_ctx,
        json!({"operation": "workspace_symbols", "query": "x"}),
    )
    .await;
    assert!(!truncated.is_error);
    assert_eq!(truncated.metadata.unwrap()["truncated"], true);
    assert_eq!(truncated.content, "Workspace symbols (201):");
}

#[tokio::test]
async fn lsp_tool_cancellation_returns_cancelled_error() {
    let dir = fixture();
    let ctx = ToolContext::new(dir.path()).with_lsp_port(Arc::new(PendingPort));
    let tool = { registry().resolve("Lsp").unwrap().tool.clone() };
    let cancel = ctx.cancel.clone();
    let worker_ctx = ctx.clone();
    let task = tokio::spawn(async move {
        tool.execute(
            json!({"operation": "hover", "path": "src/lib.rs", "line": 1, "character": 1}),
            &worker_ctx,
        )
        .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    cancel.notify_waiters();
    let result = tokio::time::timeout(std::time::Duration::from_secs(2), task)
        .await
        .expect("cancel must resolve the tool promptly")
        .expect("tool task");
    assert!(result.is_error);
    assert_eq!(result.content, LSP_CANCELLED);
}
