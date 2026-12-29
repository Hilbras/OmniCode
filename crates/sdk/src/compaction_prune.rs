//! Prune-before-summary (spec 0045b): deterministic old tool-result pruning
//! (no LLM call) inside the configurable protected head/tail boundaries.
//! The input history is never mutated; pruning only shapes the summary request.

use omnicode_config::ResolvedCompactionConfig;
use omnicode_providers::{Block, Message};

use crate::compaction_core::{estimate_tokens, estimate_tokens_for_messages};
use crate::compaction_thresholds::protected_bounds;

/// Tool results below this estimate are left verbatim in normal mode.
pub const PRUNE_MIN_TOKENS: u64 = 200;
/// First-line preview length in a pruned stub (normal mode).
pub const PRUNE_HEAD_CHARS: usize = 160;
/// First-line preview length in a pruned stub (aggressive mode).
pub const AGGRESSIVE_HEAD_CHARS: usize = 80;

/// Prepared compaction input plus deterministic prune statistics.
#[derive(Debug, Clone)]
pub struct PreparedCompaction {
    pub messages: Vec<Message>,
    pub protected_head: usize,
    pub protected_tail: usize,
    pub compactable_messages: usize,
    pub pruned_tool_results: usize,
    pub tokens_before: u64,
    pub tokens_after_prune: u64,
    pub tokens_saved: u64,
}

/// Prune boundaries for the summary input. Small histories keep one trailing
/// message readable while still allowing middle tool results to be pruned.
pub fn prune_bounds(len: usize, protect_first: usize, protect_last: usize) -> (usize, usize) {
    let (head, tail_start) = protected_bounds(len, protect_first, protect_last);
    if tail_start > head || len <= head + 1 {
        return (head, tail_start);
    }
    (head, len.saturating_sub(1).max(head))
}

/// Deterministic compact stub replacing one old tool result.
pub fn prune_tool_result_stub(name: &str, content: &str, head_chars: usize) -> String {
    let chars = content.chars().count();
    let lines = content.lines().count();
    let tokens = estimate_tokens(content);
    let first_line = content
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| truncate_chars(line, head_chars))
        .unwrap_or_default();
    let preview = if first_line.is_empty() {
        String::new()
    } else {
        format!("; first line: \"{first_line}\"")
    };
    format!(
        "[tool result pruned: {name} returned {chars} chars (~{tokens} tokens, {lines} lines){preview}]"
    )
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let clipped: String = text.chars().take(max.saturating_sub(1)).collect();
        format!("{clipped}…")
    }
}

/// Prepare history for the summary request: protect head/tail and replace old
/// middle tool results with compact deterministic stubs. No model call and no
/// durable mutation happen here.
pub fn prepare_history(
    history: &[Message],
    config: &ResolvedCompactionConfig,
    aggressive: bool,
) -> PreparedCompaction {
    let protect_last = if aggressive {
        config.protect_last.min(2)
    } else {
        config.protect_last
    };
    let (head, tail_start) = prune_bounds(history.len(), config.protect_first, protect_last);
    let min_tokens = if aggressive { 1 } else { PRUNE_MIN_TOKENS };
    let head_chars = if aggressive {
        AGGRESSIVE_HEAD_CHARS
    } else {
        PRUNE_HEAD_CHARS
    };
    let tokens_before = estimate_tokens_for_messages(history);
    let mut messages = history.to_vec();
    let mut pruned_tool_results = 0usize;
    for (index, message) in messages.iter_mut().enumerate() {
        if index < head || index >= tail_start {
            continue;
        }
        for block in &mut message.blocks {
            if let Block::ToolResult { name, content, .. } = block {
                if content.trim().is_empty() || content.starts_with("[tool result pruned:") {
                    continue;
                }
                let tokens = estimate_tokens(content);
                if tokens < min_tokens {
                    continue;
                }
                let stub = prune_tool_result_stub(name, content, head_chars);
                let stub_tokens = estimate_tokens(&stub);
                if stub_tokens >= tokens {
                    continue;
                }
                *content = stub;
                pruned_tool_results += 1;
            }
        }
    }
    let tokens_after_prune = estimate_tokens_for_messages(&messages);
    PreparedCompaction {
        messages,
        protected_head: head,
        protected_tail: history.len().saturating_sub(tail_start),
        compactable_messages: tail_start.saturating_sub(head),
        pruned_tool_results,
        tokens_before,
        tokens_after_prune,
        tokens_saved: tokens_before.saturating_sub(tokens_after_prune),
    }
}
