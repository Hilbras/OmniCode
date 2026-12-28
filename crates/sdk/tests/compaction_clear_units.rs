//! Unit tests for compaction_clear (tool-result clearer + microcompaction).

use omnicode_providers::{Block, Message, MessageOrigin, Role};
use omnicode_sdk::compaction_clear::*;
use omnicode_sdk::compaction_micro::*;

fn tool_message(call_id: &str, content: &str) -> Message {
    Message {
        role: Role::Tool,
        blocks: vec![Block::ToolResult {
            call_id: call_id.into(),
            name: "Read".into(),
            content: content.into(),
            is_error: false,
        }],
        origin: MessageOrigin::User,
    }
}

fn assistant_call(call_id: &str, name: &str, path: &str) -> Message {
    Message {
        role: Role::Assistant,
        blocks: vec![Block::ToolCall {
            id: call_id.into(),
            name: name.into(),
            args: serde_json::json!({"path": path}),
        }],
        origin: MessageOrigin::User,
    }
}

#[test]
fn microcompaction_does_nothing_below_trigger() {
    let messages = vec![
        Message::user("hi"),
        assistant_call("c1", "Read", "a.ts"),
        tool_message("c1", "ok"),
    ];
    let result = microcompact_context(
        &messages,
        &MicrocompactionOptions {
            trigger_tokens: Some(10_000),
            target_tokens: Some(5_000),
            ..Default::default()
        },
    );
    assert!(!result.truncated);
    assert_eq!(result.messages, messages);
}

#[test]
fn microcompaction_evicts_old_tool_results_and_reports_reads() {
    let big = "x".repeat(80_000);
    let messages = vec![
        Message::user("keep this request"),
        assistant_call("c1", "Read", "a.ts"),
        tool_message("c1", &big),
        assistant_call("c2", "Read", "b.ts"),
        tool_message("c2", &big),
        Message::user("latest request"),
        assistant_call("c3", "Read", "c.ts"),
        tool_message("c3", "recent result"),
    ];
    let result = microcompact_context(
        &messages,
        &MicrocompactionOptions {
            trigger_tokens: Some(1_000),
            target_tokens: Some(100),
            keep_recent_messages: Some(3),
            ..Default::default()
        },
    );
    assert!(result.truncated);
    assert!(result.tokens_after < result.tokens_before);
    assert_eq!(result.messages[0].text(), "keep this request");
    assert_eq!(result.messages[5].text(), "latest request");
    let evicted = &result.messages[2].blocks[0];
    match evicted {
        Block::ToolResult { content, .. } => {
            assert_eq!(
                content,
                "[older Read result evicted by microcompaction: re-read a.ts if needed]"
            );
        }
        _ => panic!("expected tool result"),
    }
    assert_eq!(result.messages[7].blocks[0], messages[7].blocks[0]);
    assert_eq!(result.evicted_reads, vec!["a.ts", "b.ts"]);
}

#[test]
fn microcompaction_reports_only_read_paths() {
    let big = "x".repeat(80_000);
    let messages = vec![
        Message::user("look"),
        Message {
            role: Role::Assistant,
            blocks: vec![
                Block::ToolCall {
                    id: "read-1".into(),
                    name: "Read".into(),
                    args: serde_json::json!({"path": "src/a.ts"}),
                },
                Block::ToolCall {
                    id: "grep-1".into(),
                    name: "Grep".into(),
                    args: serde_json::json!({"pattern": "x"}),
                },
            ],
            origin: MessageOrigin::User,
        },
        tool_message("read-1", &big),
        tool_message("grep-1", &big),
        Message::user("latest"),
    ];
    let result = microcompact_context(
        &messages,
        &MicrocompactionOptions {
            trigger_tokens: Some(100),
            target_tokens: Some(1),
            keep_recent_messages: Some(0),
            keep_recent_user_messages: Some(0),
            ..Default::default()
        },
    );
    assert_eq!(result.evicted_reads, vec!["src/a.ts"]);
    let grep = result
        .messages
        .iter()
        .find(|m| matches!(&m.blocks[0], Block::ToolResult { call_id, .. } if call_id == "grep-1"))
        .unwrap();
    match &grep.blocks[0] {
        Block::ToolResult { content, .. } => {
            assert_eq!(content, "[older Grep result evicted by microcompaction]");
        }
        _ => panic!("expected tool result"),
    }
}

#[test]
fn microcompaction_honors_custom_placeholder() {
    let big = "x".repeat(80_000);
    let messages = vec![
        Message::user("look"),
        assistant_call("c1", "Read", "a.ts"),
        tool_message("c1", &big),
        Message::user("latest"),
    ];
    let result = microcompact_context(
        &messages,
        &MicrocompactionOptions {
            trigger_tokens: Some(100),
            target_tokens: Some(1),
            keep_recent_messages: Some(0),
            keep_recent_user_messages: Some(0),
            placeholder: Some("[evicted]".into()),
            ..Default::default()
        },
    );
    match &result.messages[2].blocks[0] {
        Block::ToolResult { content, .. } => assert_eq!(content, "[evicted]"),
        _ => panic!("expected tool result"),
    }
    assert_eq!(result.evicted_reads, vec!["a.ts"]);
}

#[test]
fn tool_result_clearer_clears_large_old_results_past_trigger() {
    let mut clearer = ToolResultClearer::new();
    let big = "x".repeat(20_000);
    let mut messages = vec![Message::user("start")];
    for i in 0..6 {
        messages.push(assistant_call(
            &format!("c{i}"),
            "Read",
            &format!("f{i}.ts"),
        ));
        messages.push(tool_message(&format!("c{i}"), &big));
    }
    messages.push(Message::user("latest"));
    // Below trigger: untouched.
    let below = clearer.apply(&messages, 1_000_000);
    assert_eq!(below, messages);
    // Above trigger: old large results cleared, newest 3 kept.
    let cleared = clearer.apply(&messages, 20_000);
    let tool_content = |m: &Message| -> String {
        m.blocks
            .iter()
            .filter_map(|b| match b {
                Block::ToolResult { content, .. } => Some(content.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    };
    let stubs: Vec<usize> = cleared
        .iter()
        .enumerate()
        .filter(|(_, m)| tool_content(m).contains("Earlier tool result cleared"))
        .map(|(i, _)| i)
        .collect();
    assert!(!stubs.is_empty());
    // Newest 3 results stay verbatim; the 3 oldest are stubbed.
    assert_eq!(stubs.len(), 3);
    let last_tool = cleared.iter().rev().find(|m| m.role == Role::Tool).unwrap();
    assert_eq!(tool_content(last_tool), big);
    assert_eq!(cleared.last().unwrap().text(), "latest");
    // Stub includes the call label and token estimate.
    let stub = tool_content(&cleared[stubs[0]]);
    assert!(stub.contains("Read("), "{stub}");
    assert!(stub.contains("tokens"), "{stub}");
    // Second apply is idempotent.
    let again = clearer.apply(&messages, 20_000);
    assert_eq!(again, cleared);
}
