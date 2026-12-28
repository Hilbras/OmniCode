//! Memory search validation, forget and manage tool tests (spec 0022c).

mod memory_common;

use std::sync::Arc;

use memory_common::{FakeMemoryPort, record};
use omnicode_tools::ToolContext;
use omnicode_tools::builtins::registry_with_memory;
use serde_json::json;

#[tokio::test]
async fn memory_search_validates_arguments_and_port_errors() {
    let tool = registry_with_memory()
        .resolve("memory_search")
        .unwrap()
        .tool
        .clone();
    let port = Arc::new(FakeMemoryPort::new());
    for (args, expected) in [
        (json!({"query": "   "}), "Provide a non-empty query."),
        (
            json!({"query": "x", "scope": "bogus"}),
            "Invalid scope 'bogus'. Use: global, workspace, repository, session, channel.",
        ),
        (
            json!({"query": "x", "limit": 0}),
            "limit must be an integer between 1 and 25.",
        ),
        (
            json!({"query": "x", "limit": 26}),
            "limit must be an integer between 1 and 25.",
        ),
        (
            json!({"query": "x", "include_untrusted": "yes"}),
            "include_untrusted must be a boolean.",
        ),
    ] {
        let result = tool.execute(args, &port.ctx()).await;
        assert!(result.is_error);
        assert_eq!(result.content, expected);
    }
    assert!(port.searches.lock().unwrap().is_empty());

    *port.search_result.lock().unwrap() = Some(Err(
        "Memory is disabled for this session. No memories were searched.".into(),
    ));
    let disabled = tool.execute(json!({"query": "x"}), &port.ctx()).await;
    assert!(disabled.is_error);
    assert_eq!(
        disabled.content,
        "Memory is disabled for this session. No memories were searched."
    );
    let bare = tool
        .execute(json!({"query": "x"}), &ToolContext::new("/tmp"))
        .await;
    assert!(bare.is_error);
    assert_eq!(bare.content, "memory port unavailable");
}

#[tokio::test]
async fn memory_forget_handles_invalidated_active_missing_and_secret() {
    let tool = registry_with_memory()
        .resolve("memory_forget")
        .unwrap()
        .tool
        .clone();
    let port = Arc::new(FakeMemoryPort::new());
    *port.forget_result.lock().unwrap() =
        Some(Ok(omnicode_tools::memory_port::MemoryForgetResult {
            status: "invalidated".into(),
            record: Some(record(
                "mem_1",
                "wrong fact",
                "unverified",
                "repository",
                false,
            )),
            message: None,
        }));
    let result = tool
        .execute(
            json!({"id": "mem_1", "reason": "user corrected"}),
            &port.ctx(),
        )
        .await;
    assert!(!result.is_error, "{}", result.content);
    assert_eq!(
        result.content,
        "memory forget status: invalidated\nid=mem_1 content=wrong fact"
    );
    {
        let forgets = port.forgets.lock().unwrap();
        assert_eq!(forgets[0].id, "mem_1");
        assert_eq!(forgets[0].reason.as_deref(), Some("user corrected"));
    }

    let mut secret = record("mem_secret", "token value", "system", "global", false);
    secret.sensitivity = "secret".into();
    *port.forget_result.lock().unwrap() =
        Some(Ok(omnicode_tools::memory_port::MemoryForgetResult {
            status: "invalidated".into(),
            record: Some(secret),
            message: None,
        }));
    let secret_result = tool.execute(json!({"id": "mem_secret"}), &port.ctx()).await;
    assert!(!secret_result.is_error);
    assert!(
        secret_result
            .content
            .contains("content=[secret content omitted]")
    );

    *port.forget_result.lock().unwrap() =
        Some(Ok(omnicode_tools::memory_port::MemoryForgetResult {
            status: "not_found".into(),
            record: None,
            message: None,
        }));
    let missing = tool.execute(json!({"id": "mem_404"}), &port.ctx()).await;
    assert!(missing.is_error);
    assert_eq!(
        missing.content,
        "No memory with id mem_404 is visible to this session. Nothing was changed."
    );

    *port.forget_result.lock().unwrap() =
        Some(Ok(omnicode_tools::memory_port::MemoryForgetResult {
            status: "not_active".into(),
            record: None,
            message: Some("Memory mem_2 is already invalidated. Nothing was changed.".into()),
        }));
    let inactive = tool.execute(json!({"id": "mem_2"}), &port.ctx()).await;
    assert!(!inactive.is_error);
    assert_eq!(
        inactive.content,
        "Memory mem_2 is already invalidated. Nothing was changed."
    );

    *port.forget_result.lock().unwrap() =
        Some(Err("legal hold blocks forget on memory mem_3".into()));
    let held = tool.execute(json!({"id": "mem_3"}), &port.ctx()).await;
    assert!(held.is_error);
    assert!(held.content.contains("legal hold blocks forget"));

    let empty = tool.execute(json!({"id": "  "}), &port.ctx()).await;
    assert!(empty.is_error);
    assert_eq!(empty.content, "Provide a memory id to forget.");
    let no_port = tool
        .execute(json!({"id": "mem_1"}), &ToolContext::new("/tmp"))
        .await;
    assert_eq!(no_port.content, "memory port unavailable");
}

#[tokio::test]
async fn memory_manage_blocks_confirm_and_renders_actions() {
    let tool = registry_with_memory()
        .resolve("memory_manage")
        .unwrap()
        .tool
        .clone();
    let port = Arc::new(FakeMemoryPort::new());

    // The model cannot confirm its own memories.
    let confirm = tool
        .execute(json!({"action": "confirm", "id": "mem_1"}), &port.ctx())
        .await;
    assert!(confirm.is_error);
    assert_eq!(
        confirm.content,
        "Only the user can confirm a memory. Ask the user to run /memory confirm <id>."
    );
    assert!(port.manages.lock().unwrap().is_empty());

    let unknown = tool.execute(json!({"action": "dream"}), &port.ctx()).await;
    assert!(unknown.is_error);
    assert!(unknown.content.contains("Unknown action 'dream'"));
    let no_id = tool.execute(json!({"action": "show"}), &port.ctx()).await;
    assert!(no_id.is_error);
    assert_eq!(no_id.content, "Provide a memory id for action 'show'.");

    *port.manage_result.lock().unwrap() =
        Some(Ok(omnicode_tools::memory_port::MemoryManageResult {
            action: "list".into(),
            records: vec![
                record(
                    "mem_1",
                    "project uses sqlite",
                    "trusted",
                    "repository",
                    false,
                ),
                record("mem_2", "stale guess", "unverified", "global", true),
            ],
            affected_ids: Vec::new(),
            summary: String::new(),
        }));
    let listed = tool
        .execute(
            json!({"action": "list", "status": "all", "limit": 10}),
            &port.ctx(),
        )
        .await;
    assert!(!listed.is_error, "{}", listed.content);
    assert!(
        listed
            .content
            .contains("memory manage status: list\ncount=2")
    );
    assert!(
        listed
            .content
            .contains("mem_1 [trusted/repository] active user")
    );
    assert!(
        listed
            .content
            .contains("mem_2 [unverified/global (stale)] active agent")
    );
    {
        let manages = port.manages.lock().unwrap();
        assert_eq!(manages[0].action, "list");
        assert_eq!(manages[0].status.as_deref(), Some("all"));
        assert_eq!(manages[0].limit, Some(10));
    }

    *port.manage_result.lock().unwrap() =
        Some(Ok(omnicode_tools::memory_port::MemoryManageResult {
            action: "show".into(),
            records: vec![record(
                "mem_1",
                "project uses sqlite",
                "trusted",
                "repository",
                false,
            )],
            affected_ids: Vec::new(),
            summary: String::new(),
        }));
    let shown = tool
        .execute(json!({"action": "show", "id": "mem_1"}), &port.ctx())
        .await;
    assert!(!shown.is_error, "{}", shown.content);
    assert!(shown.content.contains("memory manage status: show"));
    assert!(shown.content.contains("id: mem_1"));
    assert!(shown.content.contains("provenance: user"));

    *port.manage_result.lock().unwrap() =
        Some(Ok(omnicode_tools::memory_port::MemoryManageResult {
            action: "consolidate".into(),
            records: Vec::new(),
            affected_ids: vec!["mem_old".into()],
            summary: "superseded=1 skipped_held=0 groups=1".into(),
        }));
    let consolidated = tool
        .execute(json!({"action": "consolidate"}), &port.ctx())
        .await;
    assert!(!consolidated.is_error);
    assert!(
        consolidated
            .content
            .contains("memory manage status: consolidate")
    );
    assert!(
        consolidated
            .content
            .contains("superseded=1 skipped_held=0 groups=1")
    );
    assert!(consolidated.content.contains("ids=mem_old"));

    *port.manage_result.lock().unwrap() =
        Some(Ok(omnicode_tools::memory_port::MemoryManageResult {
            action: "expire".into(),
            records: Vec::new(),
            affected_ids: vec!["mem_e1".into()],
            summary: "expired=1".into(),
        }));
    let expired = tool.execute(json!({"action": "expire"}), &port.ctx()).await;
    assert!(!expired.is_error);
    assert!(expired.content.contains("expired=1"));
    assert_eq!(
        expired.output.as_ref().unwrap()["affected_ids"],
        json!(["mem_e1"])
    );
}
