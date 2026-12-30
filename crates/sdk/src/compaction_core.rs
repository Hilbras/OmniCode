//! Compaction core (old `fullCompaction/strategy.ts` + `llm-adapter/contract/tokens.ts`):
//! token estimation, trigger/block strategy, split-count computation, and
//! compaction config constants.

use omnicode_providers::{Block, Message, Role};

use omnicode_config::ResolvedCompactionConfig;

/// Old `RECENT_CONTEXT_SIZE_RATIO`: recent context is capped at 20% of the
/// model window.
pub const RECENT_CONTEXT_SIZE_RATIO: f64 = 0.2;

/// Old `DEFAULT_COMPACTION_CONFIG`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompactionConfig {
    pub trigger_ratio: f64,
    pub block_ratio: f64,
    pub reserved_context_size: u64,
    pub max_recent_messages: usize,
    pub max_recent_user_messages: usize,
    pub max_recent_size_ratio: f64,
    pub min_overflow_reduction_ratio: f64,
    pub max_overflow_compaction_attempts: usize,
}

impl Default for CompactionConfig {
    fn default() -> Self {
        Self {
            trigger_ratio: 0.85,
            block_ratio: 0.85,
            reserved_context_size: 50_000,
            max_recent_messages: 4,
            max_recent_user_messages: usize::MAX,
            max_recent_size_ratio: RECENT_CONTEXT_SIZE_RATIO,
            min_overflow_reduction_ratio: 0.05,
            max_overflow_compaction_attempts: 3,
        }
    }
}

/// Old `estimateTokens(text)`: ASCII chars / 4 (ceil) + non-ASCII chars.
pub fn estimate_tokens(text: &str) -> u64 {
    let mut ascii = 0u64;
    let mut non_ascii = 0u64;
    for ch in text.chars() {
        if (ch as u32) <= 127 {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
    }
    ascii.div_ceil(4) + non_ascii
}

/// Old `estimateTokensForMessage`.
pub fn estimate_tokens_for_message(message: &Message) -> u64 {
    let mut total = estimate_tokens(role_name(message.role));
    for block in &message.blocks {
        total += estimate_tokens_for_block(block);
    }
    total
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::Tool => "tool",
        Role::System => "system",
    }
}

fn estimate_tokens_for_block(block: &Block) -> u64 {
    match block {
        Block::Text { text } | Block::Thinking { text, .. } => estimate_tokens(text),
        Block::ToolCall { name, args, .. } => {
            estimate_tokens(name) + estimate_tokens(&args.to_string())
        }
        Block::ToolResult { content, .. } => estimate_tokens(content),
        Block::Compaction { .. } => 0,
    }
}

/// Old `estimateTokensForMessages`.
pub fn estimate_tokens_for_messages(messages: &[Message]) -> u64 {
    messages.iter().map(estimate_tokens_for_message).sum()
}

/// Old `estimateTokensForTools` (tool specs are part of the request size).
pub fn estimate_tokens_for_tools(tools: &[omnicode_providers::ToolSpec]) -> u64 {
    tools
        .iter()
        .map(|t| {
            estimate_tokens(&t.name)
                + estimate_tokens(&t.description)
                + estimate_tokens(&t.parameters.to_string())
        })
        .sum()
}

/// Old `DefaultCompactionStrategy`: trigger/block thresholds and split counts.
pub struct CompactionStrategy {
    pub max_size: u64,
    pub config: CompactionConfig,
}

impl CompactionStrategy {
    pub fn new(max_size: u64) -> Self {
        Self {
            max_size,
            config: CompactionConfig::default(),
        }
    }

    pub fn with_config(max_size: u64, config: CompactionConfig) -> Self {
        Self { max_size, config }
    }

    fn should_use_reserved_context(&self, used_size: u64) -> bool {
        let reserved = self.config.reserved_context_size;
        reserved > 0
            && reserved < self.max_size
            && used_size.saturating_add(reserved) >= self.max_size
    }

    /// Old `shouldCompact`.
    pub fn should_compact(&self, used_size: u64) -> bool {
        if self.max_size == 0 {
            return false;
        }
        used_size as f64 >= self.max_size as f64 * self.config.trigger_ratio
            || self.should_use_reserved_context(used_size)
    }

    /// Old `shouldBlock`.
    pub fn should_block(&self, used_size: u64) -> bool {
        if self.max_size == 0 {
            return false;
        }
        used_size as f64 >= self.max_size as f64 * self.config.block_ratio
            || self.should_use_reserved_context(used_size)
    }

    /// Old `computeCompactCount`: how many leading messages to compact.
    /// `manual` compacts everything up to the last splittable boundary;
    /// `auto` keeps a recent tail (max 4 messages or 20% of the window).
    pub fn compute_compact_count(&self, messages: &[Message], manual: bool) -> usize {
        if manual {
            for i in (1..messages.len()).rev() {
                if can_split_after(messages, i) {
                    return self.fit_compact_count_to_window(messages, i + 1);
                }
            }
            return 0;
        }
        let mut recent_messages = 1usize;
        let mut recent_user_messages = 0usize;
        let mut recent_size = 0u64;
        let mut best_n: Option<usize> = None;
        while recent_messages < messages.len() {
            let split_index = messages.len() - recent_messages - 1;
            let m2 = &messages[messages.len() - recent_messages];
            if m2.role == Role::User {
                recent_user_messages += 1;
            }
            recent_size += estimate_tokens_for_message(m2);
            if can_split_after(messages, split_index) {
                best_n = Some(split_index + 1);
            }
            let reaches_max = recent_messages >= self.config.max_recent_messages
                || recent_user_messages >= self.config.max_recent_user_messages
                || recent_size as f64 >= self.max_size as f64 * self.config.max_recent_size_ratio;
            if reaches_max && best_n.is_some() {
                break;
            }
            recent_messages += 1;
        }
        self.fit_compact_count_to_window(messages, best_n.unwrap_or(0))
    }

    /// Old `reduceCompactOnOverflow`: shrink the tail on an overflow retry.
    pub fn reduce_compact_on_overflow(&self, messages: &[Message]) -> usize {
        let min_reduced_size =
            (self.max_size as f64 * self.config.min_overflow_reduction_ratio).ceil() as u64;
        let mut reduced_size = 0u64;
        let mut best_n: Option<usize> = None;
        if messages.len() < 2 {
            return messages.len();
        }
        for i in (1..messages.len() - 1).rev() {
            reduced_size += estimate_tokens_for_message(&messages[i + 1]);
            if can_split_after(messages, i) {
                best_n = Some(i + 1);
                if reduced_size >= min_reduced_size.max(1) {
                    return i + 1;
                }
            }
        }
        best_n.unwrap_or(messages.len())
    }

    fn fit_compact_count_to_window(&self, messages: &[Message], compacted_count: usize) -> usize {
        if self.max_size == 0 || compacted_count == 0 {
            return compacted_count;
        }
        let mut compacted_size: u64 = messages
            .iter()
            .take(compacted_count)
            .map(estimate_tokens_for_message)
            .sum();
        if compacted_size <= self.max_size {
            return compacted_count;
        }
        let mut best_n: Option<usize> = None;
        for n in (1..compacted_count).rev() {
            compacted_size =
                compacted_size.saturating_sub(estimate_tokens_for_message(&messages[n]));
            if !can_split_after(messages, n - 1) {
                continue;
            }
            best_n = Some(n);
            if compacted_size <= self.max_size {
                return n;
            }
        }
        best_n.unwrap_or(compacted_count)
    }
}

/// Old `canSplitAfter`: a split point is a boundary after `index` (message
/// `index` stays in the compacted prefix, `index+1` starts the tail).
fn can_split_after(messages: &[Message], index: usize) -> bool {
    let Some(m) = messages.get(index) else {
        return false;
    };
    if m.role == Role::User {
        return false;
    }
    if m.role == Role::Assistant && m.blocks.iter().any(|b| matches!(b, Block::ToolCall { .. })) {
        return false;
    }
    if messages
        .get(index + 1)
        .is_some_and(|n| n.role == Role::Tool)
    {
        return false;
    }
    if prefix_ends_with_open_tool_exchange(messages, index) {
        return false;
    }
    true
}

/// Old `prefixEndsWithOpenToolExchange`: a trailing tool message whose
/// assistant call count exceeds the results seen so far.
fn prefix_ends_with_open_tool_exchange(messages: &[Message], index: usize) -> bool {
    if messages.get(index).map(|m| m.role) != Some(Role::Tool) {
        return false;
    }
    let mut tool_result_count = 0usize;
    for i in (0..=index).rev() {
        let m = &messages[i];
        if m.role == Role::Tool {
            tool_result_count += 1;
            continue;
        }
        let calls = m
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::ToolCall { .. }))
            .count();
        return m.role == Role::Assistant && calls > tool_result_count;
    }
    false
}

/// Window/token budget helpers (old `recentContextTokenBudget`): recent
/// context keeps at most `keep_tokens`, capped at 20% of the window.
pub fn recent_context_token_budget(config: &ResolvedCompactionConfig, window_tokens: u64) -> u64 {
    if window_tokens == 0 {
        return config.keep_tokens;
    }
    config
        .keep_tokens
        .min((window_tokens as f64 * RECENT_CONTEXT_SIZE_RATIO).floor() as u64)
}
