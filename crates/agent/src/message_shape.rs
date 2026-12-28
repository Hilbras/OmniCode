//! Message-shape invariants for built model requests (spec 0043).
//!
//! - never two adjacent same-role messages (merge them deterministically);
//! - tool results live grouped in one `Tool` message;
//! - no empty messages;
//! - chronological system-role notices are allowed and keep their own role.

use omnicode_providers::{Block, Message, Role};

/// Normalize a history slice into a valid request shape.
pub fn normalize_message_shape(messages: &[Message]) -> Vec<Message> {
    let mut out: Vec<Message> = Vec::new();
    for message in messages {
        if message.blocks.is_empty() {
            continue;
        }
        if let Some(last) = out.last_mut()
            && last.role == message.role
        {
            merge_into(last, message);
            continue;
        }
        out.push(message.clone());
    }
    out
}

fn merge_into(target: &mut Message, incoming: &Message) {
    match target.role {
        Role::System => {
            let text = join_texts([target.text(), incoming.text()]);
            if !text.is_empty() {
                target.blocks = vec![Block::Text { text }];
            }
        }
        Role::User => {
            let mut merged: Vec<Block> = target
                .blocks
                .iter()
                .filter(|block| !matches!(block, Block::Text { .. }))
                .cloned()
                .collect();
            let mut texts: Vec<String> = target
                .blocks
                .iter()
                .filter_map(text_of)
                .map(str::to_string)
                .collect();
            texts.extend(
                incoming
                    .blocks
                    .iter()
                    .filter_map(text_of)
                    .map(str::to_string),
            );
            let text = join_texts(texts);
            if !text.is_empty() {
                merged.push(Block::Text { text });
            }
            merged.extend(
                incoming
                    .blocks
                    .iter()
                    .filter(|block| !matches!(block, Block::Text { .. }))
                    .cloned(),
            );
            target.blocks = merged;
        }
        Role::Tool | Role::Assistant => {
            target.blocks.extend(incoming.blocks.iter().cloned());
        }
    }
}

fn text_of(block: &Block) -> Option<&str> {
    match block {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    }
}

fn join_texts<I: IntoIterator<Item = String>>(items: I) -> String {
    items
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Return every message-shape violation in `messages` (empty when valid).
pub fn message_shape_problems(messages: &[Message]) -> Vec<String> {
    let mut problems = Vec::new();
    for (index, message) in messages.iter().enumerate() {
        if message.blocks.is_empty() {
            problems.push(format!("message {index} ({:?}) is empty", message.role));
        }
        if index > 0 && messages[index - 1].role == message.role {
            problems.push(format!(
                "adjacent same-role messages at {} and {} ({:?})",
                index - 1,
                index,
                message.role
            ));
        }
        if message.role != Role::Tool
            && message
                .blocks
                .iter()
                .any(|block| matches!(block, Block::ToolResult { .. }))
        {
            problems.push(format!(
                "message {index} ({:?}) carries tool_result outside role tool",
                message.role
            ));
        }
        if message.role == Role::Tool
            && message
                .blocks
                .iter()
                .any(|block| !matches!(block, Block::ToolResult { .. }))
        {
            problems.push(format!(
                "message {index} (tool) carries non-tool_result blocks"
            ));
        }
    }
    problems
}

/// Panic when `messages` violates the request shape (used by `build_request`).
pub fn assert_message_shape(messages: &[Message]) {
    let problems = message_shape_problems(messages);
    assert!(
        problems.is_empty(),
        "message shape violation: {}",
        problems.join("; ")
    );
}
