//! Compaction handoff shape (old `contextMemory/compactionHandoff.ts`):
//! keep real user messages (bounded), append the summary message, recent
//! context and the continuation note. Also owns the summary prefix text.

use omnicode_providers::{Block, Message, MessageOrigin, Role};

use crate::compaction_core::estimate_tokens;

/// Old `compaction-summary-prefix.md`.
pub const COMPACTION_SUMMARY_PREFIX: &str = "The conversation so far has been compacted to free up context. What follows is your own working summary of this task — use it to continue your train of thought rather than starting over. Treat it as notes, not proof: where it says a step was done, tests passed, or a fix worked, verify that yourself before relying on it. Any user messages earlier in this context are preserved verbatim from the compacted conversation; where a system-reminder note among them marks an omitted middle section, the user messages it replaced are covered by this summary. A short verbatim slice of the most recent assistant and tool exchanges follows this summary. The summary records which earlier requests were already addressed.";

pub const COMPACT_USER_MESSAGE_MAX_TOKENS: u64 = 20_000;
pub const COMPACT_USER_MESSAGE_HEAD_TOKENS: u64 = 2_000;

/// Old `ContextCompactionShapeInput`.
#[derive(Debug, Clone, Default)]
pub struct ContextCompactionShapeInput {
    pub summary: String,
    pub context_summary: Option<String>,
    pub recent_context: Option<String>,
    pub compacted_count: usize,
    pub tokens_before: u64,
    pub tokens_after: Option<u64>,
    pub summary_output_tokens: Option<u64>,
    pub request_overhead_tokens: Option<u64>,
    pub kept_user_message_count: Option<usize>,
    pub kept_head_user_message_count: Option<usize>,
    pub dropped_count: Option<usize>,
}

/// Old `ContextCompactionShape`.
#[derive(Debug, Clone)]
pub struct ContextCompactionShape {
    pub summary: String,
    pub context_summary: String,
    pub compacted_count: usize,
    pub tokens_before: u64,
    pub tokens_after: u64,
    pub kept_user_message_count: usize,
    pub kept_head_user_message_count: Option<usize>,
    pub dropped_count: Option<usize>,
    pub messages: Vec<Message>,
}

/// Old `buildContextCompactionShape`.
pub fn build_context_compaction_shape(
    history: &[Message],
    input: &ContextCompactionShapeInput,
) -> ContextCompactionShape {
    let compactable = collect_compactable_user_messages(history);
    let selection = select_compaction_user_messages(
        &compactable,
        COMPACT_USER_MESSAGE_MAX_TOKENS,
        COMPACT_USER_MESSAGE_HEAD_TOKENS,
    );
    let elision_message = selection
        .elided
        .then(|| create_compaction_elision_message(selection.omitted_tokens));
    let mut kept_messages: Vec<Message> = Vec::new();
    kept_messages.extend(selection.head.iter().cloned());
    if let Some(elision) = elision_message {
        kept_messages.push(elision);
    }
    kept_messages.extend(selection.tail.iter().cloned());
    let context_summary = input
        .context_summary
        .clone()
        .unwrap_or_else(|| input.summary.clone());
    let continuation = create_compaction_continuation_message();
    let recent_messages: Vec<Message> = match input.recent_context.as_deref() {
        Some(text) if !text.is_empty() => vec![create_compaction_recent_context_message(text)],
        _ => Vec::new(),
    };
    let tokens_after = input.tokens_after.unwrap_or_else(|| {
        input.request_overhead_tokens.unwrap_or(0)
            + input
                .summary_output_tokens
                .unwrap_or_else(|| estimate_tokens(&context_summary))
            + kept_messages
                .iter()
                .chain(recent_messages.iter())
                .chain(std::iter::once(&continuation))
                .map(crate::compaction_core::estimate_tokens_for_message)
                .sum::<u64>()
    });
    let kept_user_message_count = input
        .kept_user_message_count
        .unwrap_or(selection.head.len() + selection.tail.len());
    let kept_head_user_message_count = input
        .kept_head_user_message_count
        .or(selection.elided.then_some(selection.head.len()));
    let mut messages = kept_messages;
    messages.push(create_compaction_summary_message(&context_summary));
    messages.extend(recent_messages);
    messages.push(continuation);
    ContextCompactionShape {
        summary: input.summary.clone(),
        context_summary,
        compacted_count: input.compacted_count,
        tokens_before: input.tokens_before,
        tokens_after,
        kept_user_message_count,
        kept_head_user_message_count,
        dropped_count: input.dropped_count,
        messages,
    }
}

/// Old `buildCompactionSummaryText`: prefix + summary (or placeholder).
pub fn build_compaction_summary_text(summary: &str) -> String {
    let suffix = summary.trim();
    let suffix = if suffix.is_empty() {
        "(no summary available)"
    } else {
        suffix
    };
    format!("{COMPACTION_SUMMARY_PREFIX}\n{suffix}")
}

/// Old `createCompactionSummaryMessage`.
pub fn create_compaction_summary_message(text: &str) -> Message {
    Message {
        role: Role::User,
        blocks: vec![Block::Text {
            text: text.to_string(),
        }],
        origin: MessageOrigin::CompactionSummary,
    }
}

/// Old `createCompactionElisionMessage`.
pub fn create_compaction_elision_message(omitted_tokens: u64) -> Message {
    Message::injected(build_compaction_elision_text(omitted_tokens))
}

/// Old `buildCompactionElisionText`.
pub fn build_compaction_elision_text(omitted_tokens: u64) -> String {
    crate::todo::wrap_system_reminder(&format!(
        "Some of this conversation's user messages were omitted here during compaction: the messages above this note are the oldest user input, the messages below are the most recent, and roughly {omitted_tokens} tokens in between were dropped. The omitted content is covered by the compaction summary at the end of the conversation."
    ))
}

/// Old `createCompactionContinuationMessage`.
pub fn create_compaction_continuation_message() -> Message {
    Message::injected(build_compaction_continuation_text())
}

/// Old `buildCompactionContinuationText`.
pub fn build_compaction_continuation_text() -> String {
    crate::todo::wrap_system_reminder(
        "Context compaction is complete — continue the work that was in progress when it began.",
    )
}

/// Old `createCompactionRecentContextMessage`.
pub fn create_compaction_recent_context_message(text: &str) -> Message {
    Message::injected(text).with_origin(MessageOrigin::CompactionRecentContext)
}

/// Old `collectCompactableUserMessages`: real user input, never summaries.
pub fn collect_compactable_user_messages(messages: &[Message]) -> Vec<Message> {
    messages
        .iter()
        .filter(|m| m.is_real_user() && m.origin != MessageOrigin::CompactionSummary)
        .cloned()
        .collect()
}

/// Old `CompactionUserSelection`.
#[derive(Debug, Clone)]
pub struct CompactionUserSelection {
    pub head: Vec<Message>,
    pub tail: Vec<Message>,
    pub elided: bool,
    pub omitted_tokens: u64,
}

/// Old `selectCompactionUserMessages`: keep up to `max_tokens` of real user
/// messages (head budget + tail budget), eliding the middle.
pub fn select_compaction_user_messages(
    messages: &[Message],
    max_tokens: u64,
    head_tokens: u64,
) -> CompactionUserSelection {
    let total_tokens: u64 = messages
        .iter()
        .map(crate::compaction_core::estimate_tokens_for_message)
        .sum();
    if total_tokens <= max_tokens {
        return CompactionUserSelection {
            head: Vec::new(),
            tail: messages.to_vec(),
            elided: false,
            omitted_tokens: 0,
        };
    }
    let head_budget = head_tokens.min(max_tokens);
    let tail_budget = max_tokens - head_budget;
    let mut tail: Vec<Message> = Vec::new();
    let mut tail_remaining = tail_budget;
    let mut head_end_exclusive = messages.len();
    let mut tail_boundary_dropped_prefix: Option<Message> = None;
    for i in (0..messages.len()).rev() {
        if tail_remaining == 0 {
            break;
        }
        let message = &messages[i];
        let tokens = crate::compaction_core::estimate_tokens_for_message(message);
        if tokens <= tail_remaining {
            tail.push(message.clone());
            tail_remaining -= tokens;
            head_end_exclusive = i;
            continue;
        }
        let full_text = message_text(message);
        let kept_suffix = truncate_text_to_tokens_from_end(&full_text, tail_remaining);
        tail.push(replace_message_text(message, &kept_suffix));
        head_end_exclusive = i;
        if kept_suffix.len() < full_text.len() {
            let dropped_prefix = &full_text[..full_text.len() - kept_suffix.len()];
            tail_boundary_dropped_prefix = Some(replace_message_text(message, dropped_prefix));
        }
        break;
    }
    tail.reverse();
    let mut head_candidates: Vec<Message> =
        messages[..head_end_exclusive.min(messages.len())].to_vec();
    if let Some(prefix) = tail_boundary_dropped_prefix {
        head_candidates.push(prefix);
    }
    let mut head: Vec<Message> = Vec::new();
    let mut head_remaining = head_budget;
    for message in head_candidates {
        if head_remaining == 0 {
            break;
        }
        let tokens = crate::compaction_core::estimate_tokens_for_message(&message);
        if tokens <= head_remaining {
            head.push(message);
            head_remaining -= tokens;
            continue;
        }
        head.push(truncate_user_message(&message, head_remaining));
        break;
    }
    let kept_tokens: u64 = head
        .iter()
        .chain(tail.iter())
        .map(crate::compaction_core::estimate_tokens_for_message)
        .sum();
    CompactionUserSelection {
        head,
        tail,
        elided: true,
        omitted_tokens: total_tokens.saturating_sub(kept_tokens),
    }
}

fn message_text(message: &Message) -> String {
    message
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("")
}

fn truncate_text_to_tokens(text: &str, max_tokens: u64) -> String {
    if max_tokens == 0 {
        return String::new();
    }
    let mut ascii = 0u64;
    let mut non_ascii = 0u64;
    let mut end = 0usize;
    for (idx, ch) in text.char_indices() {
        if (ch as u32) <= 127 {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
        if ascii.div_ceil(4) + non_ascii > max_tokens {
            break;
        }
        end = idx + ch.len_utf8();
    }
    text[..end].to_string()
}

fn truncate_text_to_tokens_from_end(text: &str, max_tokens: u64) -> String {
    if max_tokens == 0 {
        return String::new();
    }
    let mut ascii = 0u64;
    let mut non_ascii = 0u64;
    let mut start = text.len();
    for (idx, ch) in text.char_indices().rev() {
        if (ch as u32) <= 127 {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
        if ascii.div_ceil(4) + non_ascii > max_tokens {
            break;
        }
        start = idx;
    }
    text[start..].to_string()
}

fn replace_message_text(message: &Message, text: &str) -> Message {
    Message {
        role: message.role,
        blocks: vec![Block::Text {
            text: text.to_string(),
        }],
        origin: message.origin,
    }
}

fn truncate_user_message(message: &Message, max_tokens: u64) -> Message {
    let text = message_text(message);
    replace_message_text(message, &truncate_text_to_tokens(&text, max_tokens))
}
