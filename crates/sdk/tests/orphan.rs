//! Drain-start orphan tool-call reconciliation (spec 0018c).

use std::fs;

use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::orphan::reconcile_orphans;
use omnicode_sdk::{Harness, runtime};
use serde_json::json;

#[test]
fn stale_tool_calls_are_reconciled_as_failed_once() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("orphan").unwrap();
    handle
        .append_event(
            "assistant_message",
            json!({
                "id": "m-1-1",
                "text": "",
                "tool_calls": [{"id": "c1", "name": "Read", "args": {}}],
            }),
        )
        .unwrap();
    handle
        .append_event(
            "tool_call",
            json!({
                "assistant_message_id": "m-1-1",
                "calls": [{"id": "c1", "name": "Read", "args": {}}],
            }),
        )
        .unwrap();
    let appended = reconcile_orphans(&handle).unwrap();
    assert_eq!(appended.len(), 1);
    let event = &appended[0];
    assert_eq!(event.kind, "tool_result");
    assert_eq!(event.payload["call_id"], "c1");
    assert_eq!(event.payload["assistant_message_id"], "m-1-1");
    assert_eq!(event.payload["is_error"], true);
    assert_eq!(event.payload["orphan"], true);
    assert!(
        event.payload["output"]
            .as_str()
            .unwrap()
            .contains("interrupted before finishing")
    );
    // Re-running is idempotent: the reconciled result resolves the call.
    assert!(reconcile_orphans(&handle).unwrap().is_empty());

    // Rebuilt history ends with a failed tool result for the stale call.
    let events = handle.events().unwrap();
    let history = runtime::history_from_events(&events);
    assert!(
        history.iter().any(|m| {
            m.role == omnicode_providers::Role::Tool
                && m.blocks.iter().any(|b| {
                    matches!(
                        b,
                        omnicode_providers::Block::ToolResult { is_error: true, .. }
                    )
                })
        }),
        "{history:?}"
    );
}

#[test]
fn completed_calls_are_not_reconciled() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("resolved").unwrap();
    handle
        .append_event(
            "tool_call",
            json!({
                "assistant_message_id": "m-1-1",
                "calls": [{"id": "c1", "name": "Read", "args": {}}],
            }),
        )
        .unwrap();
    handle
        .append_event(
            "tool_result",
            json!({"call_id": "c1", "name": "Read", "output": "ok", "is_error": false}),
        )
        .unwrap();
    assert!(reconcile_orphans(&handle).unwrap().is_empty());
}
