//! Tool-result clearing before a request (old `llmRequester/toolResultClearing.ts`):
//! when a turn request nears the window, replace older large tool results with
//! a refetch stub. Also microcompaction (old `contextMemory/microcompaction.ts`):
//! evict older tool results to a target while protecting recent messages.

use omnicode_providers::{Block, Message, Role};

use crate::compaction_core::estimate_tokens_for_message;

// ── ToolResultClearer ─────────────────────────────────────────────────────

pub const TOOL_RESULT_CLEARING_TRIGGER_RATIO: f64 = 0.5;
pub const TOOL_RESULT_CLEARING_KEEP_TOKENS: u64 = 20_000;
pub const TOOL_RESULT_CLEARING_KEEP_RATIO: f64 = 0.15;
pub const TOOL_RESULT_CLEARING_MIN_KEEP_RESULTS: usize = 3;
pub const TOOL_RESULT_CLEARING_MIN_RESULT_TOKENS: u64 = 250;
pub const TOOL_RESULT_CLEARING_MIN_BATCH_TOKENS: u64 = 10_000;
pub const TOOL_RESULT_CLEARING_MIN_BATCH_RATIO: f64 = 0.05;
const MAX_STUB_ARGUMENT_CHARS: usize = 200;

/// Old `ToolResultClearer`: clears stale large tool results before a turn
/// request reaches the provider. Stateful across requests (`cleared` set).
#[derive(Debug, Default)]
pub struct ToolResultClearer {
    cleared: std::collections::BTreeSet<String>,
}

impl ToolResultClearer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Old `apply`: render the cleared view when the request is past the
    /// trigger ratio.
    pub fn apply(&mut self, messages: &[Message], max_context_tokens: u64) -> Vec<Message> {
        self.forget_missing(messages);
        let mut view = self.render(messages);
        if max_context_tokens == 0 {
            return view;
        }
        let total: u64 = view.iter().map(estimate_tokens_for_message).sum();
        if (total as f64) < max_context_tokens as f64 * TOOL_RESULT_CLEARING_TRIGGER_RATIO {
            return view;
        }
        if self.extend(messages, max_context_tokens) {
            view = self.render(messages);
        }
        view
    }

    fn extend(&mut self, messages: &[Message], max_context_tokens: u64) -> bool {
        let keep_tokens = TOOL_RESULT_CLEARING_KEEP_TOKENS
            .min((max_context_tokens as f64 * TOOL_RESULT_CLEARING_KEEP_RATIO).floor() as u64);
        let min_batch_tokens = TOOL_RESULT_CLEARING_MIN_BATCH_TOKENS
            .min((max_context_tokens as f64 * TOOL_RESULT_CLEARING_MIN_BATCH_RATIO).floor() as u64);
        let mut candidates: Vec<String> = Vec::new();
        let mut batch_tokens = 0u64;
        let mut kept_results = 0usize;
        let mut kept_tokens = 0u64;
        let mut protecting = true;
        for message in messages.iter().rev() {
            if message.role != Role::Tool {
                continue;
            }
            let call_ids: Vec<&str> = message
                .blocks
                .iter()
                .filter_map(|b| match b {
                    Block::ToolResult { call_id, .. } => Some(call_id.as_str()),
                    _ => None,
                })
                .collect();
            let Some(call_id) = call_ids.first() else {
                continue;
            };
            if self.cleared.contains(*call_id) {
                continue;
            }
            let tokens = estimate_tokens_for_message(message);
            if protecting {
                protecting = kept_results < TOOL_RESULT_CLEARING_MIN_KEEP_RESULTS
                    || kept_tokens + tokens <= keep_tokens;
            }
            if protecting {
                kept_results += 1;
                kept_tokens += tokens;
                continue;
            }
            if tokens < TOOL_RESULT_CLEARING_MIN_RESULT_TOKENS {
                continue;
            }
            if !is_text_only(message) {
                continue;
            }
            candidates.push((*call_id).to_string());
            batch_tokens += tokens;
        }
        if candidates.is_empty() || batch_tokens < min_batch_tokens {
            return false;
        }
        for id in candidates {
            self.cleared.insert(id);
        }
        true
    }

    fn render(&self, messages: &[Message]) -> Vec<Message> {
        if self.cleared.is_empty() {
            return messages.to_vec();
        }
        // Map call id → (name, args string) from the assistant tool calls.
        let mut calls: std::collections::BTreeMap<String, (String, String)> =
            std::collections::BTreeMap::new();
        for message in messages {
            for block in &message.blocks {
                if let Block::ToolCall { id, name, args } = block {
                    calls.insert(id.clone(), (name.clone(), args.to_string()));
                }
            }
        }
        messages
            .iter()
            .map(|message| {
                if message.role != Role::Tool {
                    return message.clone();
                }
                let mut blocks = Vec::with_capacity(message.blocks.len());
                for block in &message.blocks {
                    match block {
                        Block::ToolResult {
                            call_id,
                            name,
                            content,
                            is_error,
                        } if self.cleared.contains(call_id) => {
                            let tokens = estimate_tokens_for_message(message);
                            let call = calls.get(call_id);
                            let stub = cleared_stub(call, tokens);
                            blocks.push(Block::ToolResult {
                                call_id: call_id.clone(),
                                name: name.clone(),
                                content: stub,
                                is_error: *is_error,
                            });
                        }
                        other => blocks.push(other.clone()),
                    }
                }
                Message {
                    role: message.role,
                    blocks,
                    origin: message.origin,
                }
            })
            .collect()
    }

    fn forget_missing(&mut self, messages: &[Message]) {
        if self.cleared.is_empty() {
            return;
        }
        let mut present: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for message in messages {
            for block in &message.blocks {
                if let Block::ToolResult { call_id, .. } = block {
                    present.insert(call_id.clone());
                }
            }
        }
        self.cleared.retain(|id| present.contains(id));
    }
}

fn is_text_only(message: &Message) -> bool {
    message
        .blocks
        .iter()
        .all(|b| matches!(b, Block::ToolResult { .. } | Block::Text { .. }))
}

fn cleared_stub(call: Option<&(String, String)>, tokens: u64) -> String {
    let label = match call {
        None => "tool call".to_string(),
        Some((name, args)) => {
            let shown = if args.chars().count() > MAX_STUB_ARGUMENT_CHARS {
                let clipped: String = args.chars().take(MAX_STUB_ARGUMENT_CHARS).collect();
                format!("{clipped}…")
            } else {
                args.clone()
            };
            format!("{name}({shown})")
        }
    };
    format!(
        "[Earlier tool result cleared to save context: {label} returned about {tokens} tokens. Run the tool again if you need this output.]"
    )
}
