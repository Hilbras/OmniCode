//! Microcompaction (old `contextMemory/microcompaction.ts`): evict older
//! tool results to a target while protecting recent messages.

use omnicode_providers::{Block, Message, Role};

use crate::compaction_core::estimate_tokens_for_message;

// ── Microcompaction ───────────────────────────────────────────────────────

pub const DEFAULT_MICROCOMPACTION_TRIGGER_TOKENS: u64 = 120_000;
pub const DEFAULT_MICROCOMPACTION_TARGET_TOKENS: u64 = 70_000;
pub const DEFAULT_MICROCOMPACTION_KEEP_RECENT: usize = 12;
pub const DEFAULT_MICROCOMPACTION_KEEP_RECENT_USER_MESSAGES: usize = 4;
pub const DEFAULT_MICROCOMPACTION_MAX_AGE_MS: u64 = 30 * 60 * 1000;
const DEFAULT_PLACEHOLDER: &str = "[older tool result evicted by microcompaction]";

/// Old `MicrocompactionOptions`.
#[derive(Debug, Clone, Default)]
pub struct MicrocompactionOptions {
    pub trigger_tokens: Option<u64>,
    pub target_tokens: Option<u64>,
    pub keep_recent_messages: Option<usize>,
    pub keep_recent_user_messages: Option<usize>,
    pub placeholder: Option<String>,
    pub max_message_age_ms: Option<u64>,
    pub message_times: std::collections::BTreeMap<String, u64>,
    pub now: u64,
}

/// Old `MicrocompactionResult`.
#[derive(Debug, Clone)]
pub struct MicrocompactionResult {
    pub messages: Vec<Message>,
    pub tokens_before: u64,
    pub tokens_after: u64,
    pub evicted_tool_results: usize,
    pub replaced_media: usize,
    pub truncated: bool,
    pub evicted_reads: Vec<String>,
}

/// Old `microcompactContext`: evict old tool results / media placeholders to
/// the target while keeping recent messages and recent user messages.
pub fn microcompact_context(
    messages: &[Message],
    options: &MicrocompactionOptions,
) -> MicrocompactionResult {
    let trigger_tokens = options
        .trigger_tokens
        .unwrap_or(DEFAULT_MICROCOMPACTION_TRIGGER_TOKENS)
        .max(1);
    let target_tokens = options
        .target_tokens
        .unwrap_or(DEFAULT_MICROCOMPACTION_TARGET_TOKENS)
        .max(1)
        .min(trigger_tokens);
    let keep_recent = options
        .keep_recent_messages
        .unwrap_or(DEFAULT_MICROCOMPACTION_KEEP_RECENT);
    let keep_recent_users = options
        .keep_recent_user_messages
        .unwrap_or(DEFAULT_MICROCOMPACTION_KEEP_RECENT_USER_MESSAGES);
    let placeholder = options
        .placeholder
        .clone()
        .unwrap_or_else(|| DEFAULT_PLACEHOLDER.to_string());
    let tokens_before = estimate_context_tokens(messages);
    let protected = protected_message_indices(messages, keep_recent, keep_recent_users);
    let stale = stale_message_indices(
        messages,
        &options.message_times,
        options.now,
        options.max_message_age_ms.unwrap_or(0),
        keep_recent,
    );
    let stale: Vec<usize> = stale
        .into_iter()
        .filter(|i| !protected.contains(i))
        .collect();
    let stale_set: std::collections::BTreeSet<usize> = stale.iter().copied().collect();
    if tokens_before <= trigger_tokens && stale.is_empty() {
        return MicrocompactionResult {
            messages: messages.to_vec(),
            tokens_before,
            tokens_after: tokens_before,
            evicted_tool_results: 0,
            replaced_media: 0,
            truncated: false,
            evicted_reads: Vec::new(),
        };
    }
    let mut eviction_order: Vec<usize> = stale.clone();
    eviction_order.extend((0..messages.len()).filter(|i| !stale_set.contains(i)));
    let mut stale_pending = stale.len();
    // Resolve tool results back to the call that produced them.
    let mut tool_info: std::collections::BTreeMap<String, (String, Option<String>)> =
        std::collections::BTreeMap::new();
    for message in messages {
        for block in &message.blocks {
            if let Block::ToolCall { id, name, args } = block {
                let path = args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                tool_info.insert(id.clone(), (name.clone(), path));
            }
        }
    }
    let mut evicted_reads: Vec<String> = Vec::new();
    let mut output: Vec<Message> = messages.to_vec();
    let mut tokens_after = tokens_before;
    let mut evicted_tool_results = 0usize;
    let mut replaced_media = 0usize;
    for index in eviction_order {
        if tokens_after <= target_tokens && stale_pending == 0 {
            break;
        }
        if protected.contains(&index) {
            continue;
        }
        let message = &output[index];
        let before = estimate_context_tokens(std::slice::from_ref(message));
        match evict_message_parts(message, &placeholder, &tool_info, &mut evicted_reads) {
            Some((next, tool_results, media)) => {
                let after = estimate_context_tokens(std::slice::from_ref(&next));
                if before <= after {
                    continue;
                }
                output[index] = next;
                tokens_after = tokens_after.saturating_sub(before - after);
                evicted_tool_results += tool_results;
                replaced_media += media;
                if stale_set.contains(&index) {
                    stale_pending = stale_pending.saturating_sub(1);
                }
            }
            None => continue,
        }
    }
    let tokens_after = estimate_context_tokens(&output);
    MicrocompactionResult {
        messages: output,
        tokens_before,
        tokens_after,
        evicted_tool_results,
        replaced_media,
        truncated: evicted_tool_results > 0 || replaced_media > 0,
        evicted_reads,
    }
}

/// Old `estimateContextTokens`.
pub fn estimate_context_tokens(messages: &[Message]) -> u64 {
    messages.iter().map(estimate_tokens_for_message).sum()
}

fn protected_message_indices(
    messages: &[Message],
    keep_recent: usize,
    keep_recent_user_messages: usize,
) -> std::collections::BTreeSet<usize> {
    let mut protected = std::collections::BTreeSet::new();
    let start = messages.len().saturating_sub(keep_recent);
    for index in start..messages.len() {
        protected.insert(index);
    }
    let mut preserved_users = 0usize;
    for index in (0..messages.len()).rev() {
        if preserved_users >= keep_recent_user_messages {
            break;
        }
        if messages[index].role == Role::User {
            protected.insert(index);
            preserved_users += 1;
        }
    }
    protected
}

/// Old `staleMessageIndices`: indices older than `max_age_ms` (by `id` in the
/// times map), excluding the last `protected_count` messages.
pub fn stale_message_indices(
    messages: &[Message],
    times: &std::collections::BTreeMap<String, u64>,
    now: u64,
    max_age_ms: u64,
    protected_count: usize,
) -> Vec<usize> {
    if max_age_ms == 0 {
        return Vec::new();
    }
    let cutoff = now.saturating_sub(max_age_ms);
    let end = messages.len().saturating_sub(protected_count);
    let mut out = Vec::new();
    for index in 0..end {
        let id = format!("m{index}");
        if let Some(time) = times.get(&id)
            && *time < cutoff
        {
            out.push(index);
        }
    }
    out
}

fn evict_message_parts(
    message: &Message,
    placeholder: &str,
    tool_info: &std::collections::BTreeMap<String, (String, Option<String>)>,
    evicted_reads: &mut Vec<String>,
) -> Option<(Message, usize, usize)> {
    if message.role == Role::Tool {
        let mut blocks = Vec::with_capacity(message.blocks.len());
        let mut evicted = 0usize;
        for block in &message.blocks {
            match block {
                Block::ToolResult {
                    call_id,
                    name,
                    content,
                    is_error,
                } => {
                    if content == placeholder {
                        blocks.push(block.clone());
                        continue;
                    }
                    let info = tool_info.get(call_id);
                    if let Some((tool_name, Some(path))) = info
                        && (tool_name == "Read" || tool_name == "ReadMediaFile")
                    {
                        evicted_reads.push(path.clone());
                    }
                    let body = if placeholder == DEFAULT_PLACEHOLDER {
                        match info {
                            Some((tool_name, Some(path))) => format!(
                                "[older {tool_name} result evicted by microcompaction: re-read {path} if needed]"
                            ),
                            Some((tool_name, None)) => {
                                format!("[older {tool_name} result evicted by microcompaction]")
                            }
                            None => placeholder.to_string(),
                        }
                    } else {
                        placeholder.to_string()
                    };
                    blocks.push(Block::ToolResult {
                        call_id: call_id.clone(),
                        name: name.clone(),
                        content: body,
                        is_error: *is_error,
                    });
                    evicted += 1;
                }
                other => blocks.push(other.clone()),
            }
        }
        if evicted == 0 {
            return None;
        }
        return Some((
            Message {
                role: message.role,
                blocks,
                origin: message.origin,
            },
            1,
            0,
        ));
    }
    // Non-tool messages only lose media blocks (not represented in v2's
    // canonical Block enum, so nothing to replace).
    None
}
