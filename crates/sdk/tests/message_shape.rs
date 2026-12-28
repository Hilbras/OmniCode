//! Message-shape invariants (spec 0043).

use omnicode_agent::message_shape::message_shape_problems;
use omnicode_agent::{AgentConfig, assert_message_shape, build_request, normalize_message_shape};
use omnicode_providers::{Block, Message, MessageOrigin, Role};
use omnicode_sdk::events::SdkEvent;
use omnicode_sdk::runtime;
use serde_json::{Value, json};

fn assistant(text: &str) -> Message {
    Message {
        role: Role::Assistant,
        blocks: vec![Block::Text { text: text.into() }],
        origin: MessageOrigin::User,
    }
}

fn tool_message(id: &str, content: &str) -> Message {
    Message {
        role: Role::Tool,
        blocks: vec![Block::ToolResult {
            call_id: id.into(),
            name: "Read".into(),
            content: content.into(),
            is_error: false,
        }],
        origin: MessageOrigin::User,
    }
}

fn ev(seq: u64, kind: &str, payload: Value) -> SdkEvent {
    SdkEvent {
        seq,
        kind: kind.into(),
        ts: 0,
        session_id: "s-test".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    }
}

#[test]
fn normalize_merges_same_roles_and_groups_tool_results() {
    let messages = vec![
        Message::user("first"),
        Message::injected("<system-reminder>note</system-reminder>"),
        assistant("answer"),
        tool_message("c1", "one"),
        tool_message("c2", "two"),
    ];
    let problems = message_shape_problems(&messages);
    assert!(
        problems.iter().any(|p| p.contains("adjacent same-role")),
        "{problems:?}"
    );
    let normalized = normalize_message_shape(&messages);
    let roles: Vec<Role> = normalized.iter().map(|m| m.role).collect();
    assert_eq!(roles, vec![Role::User, Role::Assistant, Role::Tool]);
    assert_eq!(normalized[0].blocks.len(), 1);
    assert_eq!(
        normalized[0].text(),
        "first\n\n<system-reminder>note</system-reminder>"
    );
    assert_eq!(normalized[0].origin, MessageOrigin::User);
    assert_eq!(normalized[2].blocks.len(), 2);
    assert!(message_shape_problems(&normalized).is_empty());
    assert_message_shape(&normalized);

    // build_request normalizes and asserts the built request.
    let config = AgentConfig::new("/tmp", "model");
    let request = build_request(&config, &messages, &[]);
    assert_eq!(request.messages, normalized);
    assert_message_shape(&request.messages);
}

#[test]
#[should_panic(expected = "message shape violation")]
fn assert_message_shape_panics_on_adjacent_same_roles() {
    let bad = vec![Message::user("one"), Message::user("two")];
    assert_message_shape(&bad);
}

#[test]
fn history_normalizes_reminders_steer_and_compaction_requests() {
    let events = vec![
        ev(1, "prompt_submitted", json!({"text": "hi"})),
        ev(
            2,
            "reminder_injected",
            json!({"source": "date", "text": "REMINDER-DATE"}),
        ),
        ev(
            3,
            "reminder_injected",
            json!({"source": "todo", "text": "REMINDER-TODO"}),
        ),
        ev(4, "assistant_message", json!({"text": "answer"})),
        ev(5, "prompt_steered", json!({"text": "old steer"})),
        ev(
            6,
            "tool_result",
            json!({"call_id": "c1", "name": "Read", "output": "a", "is_error": false}),
        ),
        ev(
            7,
            "tool_result",
            json!({"call_id": "c2", "name": "Read", "output": "b", "is_error": false}),
        ),
        ev(8, "steer_delivered", json!({"text": "new steer"})),
    ];
    let history = runtime::history_from_events(&events);
    assert!(message_shape_problems(&history).is_empty(), "{history:?}");
    let roles: Vec<Role> = history.iter().map(|m| m.role).collect();
    assert_eq!(
        roles,
        vec![Role::User, Role::Assistant, Role::Tool, Role::User]
    );
    assert!(history[0].text().contains("REMINDER-DATE"));
    assert!(history[0].text().contains("REMINDER-TODO"));
    assert_eq!(history[2].blocks.len(), 2);
    assert_eq!(history[3].text(), "new steer");
    assert!(!history.iter().any(|m| m.text().contains("old steer")));

    // Legacy logs without steer_delivered still reconstruct prompt_steered.
    let legacy = vec![
        ev(1, "prompt_submitted", json!({"text": "p"})),
        ev(2, "prompt_steered", json!({"text": "legacy steer"})),
    ];
    let legacy_history = runtime::history_from_events(&legacy);
    assert_eq!(legacy_history.len(), 1);
    assert!(legacy_history[0].text().contains("legacy steer"));

    // Reminders are turn-scoped: an older turn's reminder is not replayed.
    let two_turns = vec![
        ev(1, "prompt_submitted", json!({"text": "one"})),
        ev(
            2,
            "reminder_injected",
            json!({"source": "date", "text": "OLD-REMINDER"}),
        ),
        ev(3, "assistant_message", json!({"text": "reply"})),
        ev(4, "prompt_submitted", json!({"text": "two"})),
    ];
    let next = runtime::history_from_events(&two_turns);
    assert!(!next.iter().any(|m| m.text().contains("OLD-REMINDER")));

    // Compaction handoff rows stay verbatim in history; request assembly
    // normalizes them into a strictly alternating shape.
    let compacted = vec![
        ev(1, "prompt_submitted", json!({"text": "first"})),
        ev(2, "assistant_message", json!({"text": "a"})),
        ev(3, "compaction_applied", json!({"summary": "old stuff"})),
        ev(4, "prompt_submitted", json!({"text": "next"})),
    ];
    let raw = runtime::history_from_events(&compacted);
    assert!(raw.len() >= 2);
    let config = AgentConfig::new("/tmp", "model");
    let request = build_request(&config, &raw, &[]);
    assert!(
        message_shape_problems(&request.messages).is_empty(),
        "{:?}",
        request.messages
    );
    let joined = request
        .messages
        .iter()
        .map(Message::text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("old stuff"));
    assert!(joined.contains("next"));
}
