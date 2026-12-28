//! Unit tests for compaction_handoff (handoff shape, user message selection).

use omnicode_providers::{Block, Message, MessageOrigin, Role};
use omnicode_sdk::compaction_handoff::*;

fn user(text: &str) -> Message {
    Message::user(text)
}

fn assistant(text: &str) -> Message {
    Message {
        role: Role::Assistant,
        blocks: vec![Block::Text { text: text.into() }],
        origin: MessageOrigin::User,
    }
}

#[test]
fn shape_keeps_user_messages_then_summary_recent_and_continuation() {
    let history = vec![user("u1"), assistant("a1"), user("u2"), assistant("a2")];
    let shape = build_context_compaction_shape(
        &history,
        &ContextCompactionShapeInput {
            summary: "summary".into(),
            compacted_count: 4,
            tokens_before: 100,
            ..Default::default()
        },
    );
    assert_eq!(shape.kept_user_message_count, 2);
    assert_eq!(shape.messages.len(), 4);
    assert_eq!(shape.messages[0].text(), "u1");
    assert_eq!(shape.messages[1].text(), "u2");
    assert_eq!(shape.messages[2].origin, MessageOrigin::CompactionSummary);
    assert!(shape.messages[2].text().contains("summary"));
    assert_eq!(shape.messages[3].origin, MessageOrigin::Injection);
    assert!(
        shape.messages[3]
            .text()
            .contains("Context compaction is complete")
    );
    assert!(shape.tokens_after > 0);
}

#[test]
fn shape_includes_recent_context_message_before_continuation() {
    let history = vec![user("u1")];
    let shape = build_context_compaction_shape(
        &history,
        &ContextCompactionShapeInput {
            summary: "summary".into(),
            recent_context: Some("[Assistant]: hi".into()),
            compacted_count: 1,
            tokens_before: 10,
            ..Default::default()
        },
    );
    let kinds: Vec<MessageOrigin> = shape.messages.iter().map(|m| m.origin).collect();
    assert_eq!(
        kinds,
        vec![
            MessageOrigin::User,
            MessageOrigin::CompactionSummary,
            MessageOrigin::CompactionRecentContext,
            MessageOrigin::Injection
        ]
    );
}

#[test]
fn ignores_injected_messages_when_keeping_user_input() {
    let history = vec![
        user("real"),
        Message::injected("<system-reminder>nope</system-reminder>"),
    ];
    let shape = build_context_compaction_shape(
        &history,
        &ContextCompactionShapeInput {
            summary: "s".into(),
            compacted_count: 2,
            tokens_before: 1,
            ..Default::default()
        },
    );
    assert_eq!(shape.kept_user_message_count, 1);
    assert_eq!(shape.messages[0].text(), "real");
}

#[test]
fn oversized_user_messages_are_elided_with_head_and_tail() {
    let big = "x".repeat(200_000); // 50k tokens
    let history = vec![user(&big), user(&big), user(&big)];
    let shape = build_context_compaction_shape(
        &history,
        &ContextCompactionShapeInput {
            summary: "s".into(),
            compacted_count: 3,
            tokens_before: 1,
            ..Default::default()
        },
    );
    assert!(shape.kept_head_user_message_count.is_some());
    let elision = shape
        .messages
        .iter()
        .find(|m| m.text().contains("omitted here during compaction"));
    assert!(elision.is_some());
    // The elision text is wrapped in a system reminder.
    assert!(elision.unwrap().text().starts_with("<system-reminder>"));
}

#[test]
fn summary_text_has_prefix_and_placeholder() {
    let text = build_compaction_summary_text("hello");
    assert!(text.starts_with(COMPACTION_SUMMARY_PREFIX));
    assert!(text.ends_with("\nhello"));
    let empty = build_compaction_summary_text("   ");
    assert!(empty.ends_with("(no summary available)"));
}
