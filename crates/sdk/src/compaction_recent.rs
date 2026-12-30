//! Compaction recent context (old `fullCompaction/recentContext.ts`): a short
//! verbatim slice of the newest assistant/tool exchanges that fits the token
//! budget, plus the flattened-history fallback used when the summary request
//! itself is too large.

use omnicode_providers::{Block, Message, Role};

use crate::compaction_core::estimate_tokens;

pub const DEFAULT_KEEP_TOKENS: u64 = 15_000;
pub const DEFAULT_TOOL_OUTPUT_MAX_CHARS: usize = 1_250;
const EXCHANGE_JOIN_TOKENS: u64 = 1;

/// Old `truncateToolOutput`.
pub fn truncate_tool_output(value: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    let head: String = value.chars().take(max_chars).collect();
    format!("{head}\n[truncated]")
}

/// Old `messageToText`: render one message for the recent-context slice.
pub fn message_to_text(message: &Message, max_chars: usize) -> String {
    match message.role {
        Role::User => {
            let text: String = message
                .blocks
                .iter()
                .filter_map(|b| match b {
                    Block::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            if text.is_empty() {
                String::new()
            } else {
                format!("[User]: {text}")
            }
        }
        Role::Assistant => {
            let mut lines: Vec<String> = Vec::new();
            for block in &message.blocks {
                match block {
                    Block::Text { text } => lines.push(format!("[Assistant]: {text}")),
                    Block::Thinking { text, .. } if !text.is_empty() => {
                        lines.push(format!("[Assistant reasoning]: {text}"));
                    }
                    Block::ToolCall { name, args, .. } => {
                        lines.push(format!("[Assistant tool call]: {name}({args})"));
                    }
                    _ => {}
                }
            }
            lines.join("\n")
        }
        Role::Tool => {
            let text: String = message
                .blocks
                .iter()
                .filter_map(|b| match b {
                    Block::ToolResult { content, .. } => Some(content.as_str()),
                    Block::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("");
            format!("[Tool result]: {}", truncate_tool_output(&text, max_chars))
        }
        Role::System => {
            let text: String = message
                .blocks
                .iter()
                .filter_map(|b| match b {
                    Block::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            if text.is_empty() {
                String::new()
            } else {
                format!("[System]: {text}")
            }
        }
    }
}

struct RecentEntry<'a> {
    message: &'a Message,
    text: String,
    index: usize,
}

/// Old `buildRecentContextText`: keep the newest non-user exchanges that fit
/// `keep_tokens`, stopping at the last user message boundary.
pub fn build_recent_context_text(
    messages: &[Message],
    keep_tokens: u64,
    max_chars: usize,
) -> Option<String> {
    let entries: Vec<RecentEntry> = messages
        .iter()
        .enumerate()
        .filter_map(|(index, message)| {
            let text = message_to_text(message, max_chars);
            (!text.is_empty()).then_some(RecentEntry {
                message,
                text,
                index,
            })
        })
        .collect();
    if entries.is_empty() {
        return None;
    }
    let budgeted: Vec<&RecentEntry> = entries
        .iter()
        .filter(|e| e.message.role != Role::User)
        .collect();
    if budgeted.is_empty() {
        return None;
    }
    let mut total = 0u64;
    let mut dropped = budgeted.len();
    while dropped > 0 {
        let next = total + estimate_tokens(&budgeted[dropped - 1].text);
        if next > keep_tokens {
            break;
        }
        total = next;
        dropped -= 1;
    }
    dropped = dropped.min(budgeted.len() - 1);
    let boundary = last_user_index_before(&entries, budgeted[dropped].index);
    let kept: Vec<&RecentEntry> = entries
        .iter()
        .filter(|e| boundary.is_none_or(|b| e.index > b) && e.message.role != Role::User)
        .collect();
    if kept.is_empty() {
        return None;
    }
    Some(
        kept.iter()
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n"),
    )
}

fn last_user_index_before(entries: &[RecentEntry], index: usize) -> Option<usize> {
    for entry in entries.iter().rev() {
        if entry.index >= index {
            continue;
        }
        if entry.message.role == Role::User {
            return Some(entry.index);
        }
    }
    None
}

/// Old `flattenAndDropOldest`: collapse the whole history into one user
/// message (exchanges joined) that fits `target_tokens`.
pub fn flatten_and_drop_oldest(
    messages: &[Message],
    target_tokens: u64,
    max_chars: usize,
) -> Option<(String, usize)> {
    let mut exchanges: Vec<String> = Vec::new();
    for message in messages {
        let text = message_to_text(message, max_chars);
        if text.is_empty() {
            continue;
        }
        if message.role == Role::User || exchanges.is_empty() {
            exchanges.push(text);
        } else if let Some(last) = exchanges.last_mut() {
            last.push('\n');
            last.push_str(&text);
        }
    }
    if exchanges.is_empty() {
        return None;
    }
    let note = |omitted: usize| -> String {
        if omitted > 0 {
            format!(
                "[{omitted} older {} omitted]\n\n",
                if omitted == 1 {
                    "exchange"
                } else {
                    "exchanges"
                }
            )
        } else {
            String::new()
        }
    };
    let room = target_tokens.saturating_sub(estimate_tokens(&note(exchanges.len())));
    let mut total = 0u64;
    let mut dropped = exchanges.len();
    while dropped > 0 {
        let next = total + estimate_tokens(&exchanges[dropped - 1]) + EXCHANGE_JOIN_TOKENS;
        if next > room {
            break;
        }
        total = next;
        dropped -= 1;
    }
    let kept: Vec<String> = exchanges[dropped..].to_vec();
    if kept.is_empty() {
        return None;
    }
    let omitted = exchanges.len() - kept.len();
    Some((format!("{}{}", note(omitted), kept.join("\n\n")), omitted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use omnicode_providers::MessageOrigin;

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

    fn tool(call_id: &str, content: &str) -> Message {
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

    #[test]
    fn truncate_tool_output_marks_truncation() {
        let text = truncate_tool_output(&"x".repeat(200), 20);
        assert!(text.contains("[truncated]"));
        assert_eq!(truncate_tool_output("short", 20), "short");
        assert_eq!(truncate_tool_output("anything", 0), "");
    }

    #[test]
    fn message_to_text_formats_each_role() {
        assert_eq!(message_to_text(&user("hi"), 100), "[User]: hi");
        assert_eq!(message_to_text(&assistant("yo"), 100), "[Assistant]: yo");
        let t = message_to_text(&tool("c1", &"z".repeat(200)), 20);
        assert!(t.starts_with("[Tool result]: "));
        assert!(t.contains("[truncated]"));
        let call = Message {
            role: Role::Assistant,
            blocks: vec![Block::ToolCall {
                id: "c".into(),
                name: "Read".into(),
                args: serde_json::json!({"path": "a"}),
            }],
            origin: MessageOrigin::User,
        };
        assert!(message_to_text(&call, 100).contains("[Assistant tool call]: Read("));
    }

    #[test]
    fn recent_context_keeps_newest_exchanges_and_never_users() {
        let conversation = vec![
            user("first request"),
            assistant("first answer"),
            user("second request"),
            assistant("second answer"),
            user("third request"),
            assistant("third answer"),
        ];
        let text = build_recent_context_text(&conversation, 12, 1_250).unwrap();
        assert!(text.contains("[Assistant]: third answer"));
        assert!(!text.contains("[Assistant]: first answer"));
        assert!(!text.contains("[User]:"));
        // Only user messages → no budgeted content.
        assert!(build_recent_context_text(&[user("only user")], 100, 100).is_none());
    }

    #[test]
    fn flatten_and_drop_oldest_notes_omitted_exchanges() {
        let conversation = vec![
            user("first request"),
            assistant("first answer"),
            user("second request"),
            assistant("second answer"),
        ];
        assert!(flatten_and_drop_oldest(&[], 100, 1_250).is_none());
        let (text, omitted) = flatten_and_drop_oldest(&conversation, 30, 1_250).unwrap();
        assert_eq!(omitted, 1);
        assert!(text.starts_with("[1 older exchange omitted]"));
        assert!(text.contains("second request"));
        assert!(!text.contains("first request"));
        let (text, omitted) = flatten_and_drop_oldest(&conversation, 10_000, 1_250).unwrap();
        assert_eq!(omitted, 0);
        assert!(text.contains("first request"));
        assert!(text.contains("second answer"));
        // Tool output truncation inside the flattened text.
        let with_tool = vec![user("run it"), tool("call-1", &"z".repeat(200))];
        let (text, _) = flatten_and_drop_oldest(&with_tool, 10_000, 20).unwrap();
        assert!(text.contains("[truncated]"));
    }
}
