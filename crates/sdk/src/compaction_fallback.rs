//! Deterministic fallback summary (spec 0045b): used when model summary
//! generation stalls/fails repeatedly. No model call, no durable mutation;
//! produces a structured handoff summary from the preserved history.

use omnicode_providers::{Block, Message};

use crate::compaction_core::estimate_tokens_for_messages;

const SNIPPET_CHARS: usize = 400;
const MAX_FILES: usize = 10;

/// Build a deterministic structured summary for `history`.
pub fn fallback_summary(
    history: &[Message],
    instruction: Option<&str>,
    reason: Option<&str>,
) -> String {
    let messages = history.len();
    let tokens = estimate_tokens_for_messages(history);
    let objective = history
        .iter()
        .rev()
        .find(|message| message.is_real_user())
        .map(|message| collapse(&message.text(), SNIPPET_CHARS))
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "(unknown)".into());
    let last_assistant = history
        .iter()
        .rev()
        .filter(|message| message.role == omnicode_providers::Role::Assistant)
        .map(|message| collapse(&message.text(), SNIPPET_CHARS))
        .find(|text| !text.is_empty());
    let files = relevant_files(history);
    let reason_line = match reason.map(str::trim).filter(|r| !r.is_empty()) {
        Some(reason) => collapse(reason, 240),
        None => "summary model unavailable".to_string(),
    };
    let requirement = match instruction.map(str::trim).filter(|i| !i.is_empty()) {
        Some(focus) => format!("- Focus requested: {}", collapse(focus, 300)),
        None => "- (none)".to_string(),
    };
    let files_block = if files.is_empty() {
        "- (none)".to_string()
    } else {
        files
            .iter()
            .map(|path| format!("- `{path}`: recently referenced"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let context_block = match last_assistant {
        Some(text) => format!("- Latest assistant note: {text}"),
        None => "- (none)".to_string(),
    };
    format!(
        "## Objective\n- {objective}\n\n## Requirements\n{requirement}\n\n## Decisions\n- Deterministic fallback summary used because model summarization was unavailable ({reason_line}).\n\n## Work State\n### Completed\n- Earlier conversation captured ({messages} message(s), ~{tokens} tokens before compaction).\n\n### Active\n- Continue from the latest user request and preserved recent context.\n\n### Blocked\n- (none)\n\n## Next Move\n1. Continue the task described in Objective using the preserved recent context.\n\n## Relevant Files\n{files_block}\n\n## Important Context\n{context_block}"
    )
}

fn collapse(text: &str, max_chars: usize) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() <= max_chars {
        joined
    } else {
        let clipped: String = joined.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{clipped}…")
    }
}

fn relevant_files(history: &[Message]) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for message in history {
        for block in &message.blocks {
            let Block::ToolCall { args, .. } = block else {
                continue;
            };
            let path = args
                .get("path")
                .or_else(|| args.get("file_path"))
                .and_then(|value| value.as_str())
                .map(str::trim)
                .filter(|path| !path.is_empty());
            if let Some(path) = path
                && !files.iter().any(|existing| existing == path)
                && files.len() < MAX_FILES
            {
                files.push(path.to_string());
            }
        }
    }
    files
}
