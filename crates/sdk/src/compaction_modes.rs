//! Manual `/compact` modes (spec 0045b): one shared parser for TUI/CLI/SDK
//! (`here [N]`, focus text, `--preview`, `--aggressive`), boundary-aware
//! partial split/rejoin and side-effect-free preview reporting.

use omnicode_config::ResolvedCompactionConfig;
use omnicode_providers::{Message, Role};

use crate::compaction_core::estimate_tokens_for_messages;

/// Exchanges preserved verbatim when `here` has no explicit count.
pub const DEFAULT_KEEP_LAST_EXCHANGES: usize = 2;
/// Hard ceiling for `here [N]` (clamped, not rejected).
pub const MAX_KEEP_LAST_EXCHANGES: usize = 100;

/// Parsed `/compact` arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactRequest {
    pub preview: bool,
    pub aggressive: bool,
    pub partial: bool,
    pub keep_last: usize,
    pub focus: Option<String>,
}

impl Default for CompactRequest {
    fn default() -> Self {
        Self {
            preview: false,
            aggressive: false,
            partial: false,
            keep_last: DEFAULT_KEEP_LAST_EXCHANGES,
            focus: None,
        }
    }
}

impl CompactRequest {
    /// Human-readable selector shown on compaction blocks/logs.
    pub fn display_instruction(&self) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        if self.partial {
            parts.push(format!("here {}", self.keep_last));
        }
        if self.aggressive {
            parts.push("--aggressive".into());
        }
        if let Some(focus) = self
            .focus
            .as_deref()
            .map(str::trim)
            .filter(|f| !f.is_empty())
        {
            parts.push(focus.to_string());
        }
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}

/// Parse `/compact` arguments: flags anywhere (`--preview`/`--dry-run`/
/// `--aggressive`), then `here [N]` / `up to here [N]` boundary form, then
/// optional focus text.
pub fn parse_compact_args(raw: &str) -> CompactRequest {
    let mut preview = false;
    let mut aggressive = false;
    let mut kept: Vec<&str> = Vec::new();
    for token in raw.split_whitespace() {
        match token.to_ascii_lowercase().as_str() {
            "--preview" | "--dry-run" | "--dryrun" => preview = true,
            "--aggressive" => aggressive = true,
            _ => kept.push(token),
        }
    }
    let mut index = 0usize;
    let mut partial = false;
    let mut keep_last = DEFAULT_KEEP_LAST_EXCHANGES;
    if kept
        .first()
        .is_some_and(|token| token.eq_ignore_ascii_case("up"))
        && kept
            .get(1)
            .is_some_and(|token| token.eq_ignore_ascii_case("to"))
        && kept
            .get(2)
            .is_some_and(|token| token.eq_ignore_ascii_case("here"))
    {
        partial = true;
        index = 3;
    } else if kept
        .first()
        .is_some_and(|token| token.eq_ignore_ascii_case("here"))
    {
        partial = true;
        index = 1;
    }
    if partial
        && let Some(value) = kept.get(index)
        && let Ok(parsed) = value.parse::<usize>()
    {
        keep_last = parsed.clamp(1, MAX_KEEP_LAST_EXCHANGES);
        index += 1;
    }
    let focus = {
        let rest = kept[index..].join(" ");
        let trimmed = rest.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    };
    CompactRequest {
        preview,
        aggressive,
        partial,
        keep_last,
        focus,
    }
}

/// Split history into `(head, tail)` for `here [N]`: `tail` starts at the
/// earliest of the newest `keep_last` real-user exchanges and is preserved
/// verbatim; `head` is summarized. Returns `(history, [])` when the split
/// would keep everything (caller falls back to full compression).
pub fn split_history_for_partial_compact(
    history: &[Message],
    keep_last: usize,
) -> (Vec<Message>, Vec<Message>) {
    let keep_last = keep_last.max(1);
    if history.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mut boundary = None;
    let mut seen = 0usize;
    for (index, message) in history.iter().enumerate().rev() {
        if message.is_real_user() {
            boundary = Some(index);
            seen += 1;
            if seen >= keep_last {
                break;
            }
        }
    }
    match boundary {
        Some(index) if index > 0 => (history[..index].to_vec(), history[index..].to_vec()),
        _ => (history.to_vec(), Vec::new()),
    }
}

/// Rejoin a compressed head with a verbatim tail while defending the seam's
/// role alternation (merge same-role user/assistant messages).
pub fn rejoin_compressed_head_and_tail(
    mut head: Vec<Message>,
    mut tail: Vec<Message>,
) -> Vec<Message> {
    if tail.is_empty() {
        return head;
    }
    if head.is_empty() {
        return tail;
    }
    let merge = {
        let last = head.last().expect("non-empty checked");
        let first = tail.first().expect("non-empty checked");
        last.role == first.role && matches!(last.role, Role::User | Role::Assistant)
    };
    if merge {
        let first = tail.remove(0);
        let last = head.last_mut().expect("non-empty checked");
        last.blocks.extend(first.blocks);
    }
    head.extend(tail);
    head
}

/// Preview of one manual compaction request (no events, no mutation).
#[derive(Debug, Clone, PartialEq)]
pub struct CompactPreview {
    pub total_messages: usize,
    pub head_messages: usize,
    pub tail_messages: usize,
    pub tokens_before: u64,
    pub tokens_after_prune: u64,
    pub pruned_tool_results: usize,
    pub protected_head: usize,
    pub protected_tail: usize,
    pub partial_effective: bool,
    pub focus: Option<String>,
    pub aggressive: bool,
    pub lines: Vec<String>,
}

impl CompactPreview {
    pub fn render(&self) -> String {
        self.lines.join("\n")
    }
}

/// Compute the preview report from the current history.
pub fn preview_from_history(
    history: &[Message],
    request: &CompactRequest,
    resolved: &ResolvedCompactionConfig,
    overhead_tokens: u64,
) -> CompactPreview {
    let total_messages = history.len();
    let total_tokens = estimate_tokens_for_messages(history) + overhead_tokens;
    let (head, tail) = if request.partial {
        split_history_for_partial_compact(history, request.keep_last)
    } else {
        (history.to_vec(), Vec::new())
    };
    let partial_effective = request.partial && !tail.is_empty();
    let engine = crate::compaction_engine::default_engine();
    let prepared = engine.prepare(&head, resolved, request.aggressive);
    let tokens_after_prune = prepared.tokens_after_prune + overhead_tokens;
    let mut lines = vec![
        "Preview — no changes made.".to_string(),
        format!(
            "Would compress {} of {} message(s) (~{} tokens currently in context).",
            head.len(),
            total_messages,
            total_tokens
        ),
    ];
    if partial_effective {
        lines.push(format!(
            "Boundary: keeping the last {} exchange(s) ({} message(s)) verbatim.",
            request.keep_last,
            tail.len()
        ));
    } else if request.partial {
        lines.push(
            "Boundary: 'here' split would keep everything — falling back to full compression."
                .to_string(),
        );
    }
    lines.push(format!(
        "Protected head/tail: {}/{} message(s); would prune {} old tool result(s) (~{} tokens).",
        prepared.protected_head,
        prepared.protected_tail,
        prepared.pruned_tool_results,
        prepared.tokens_saved
    ));
    if let Some(focus) = request.focus.as_deref().filter(|f| !f.trim().is_empty()) {
        lines.push(format!("Focus topic: \"{}\"", focus.trim()));
    }
    if request.aggressive {
        lines.push(
            "Aggressive mode: recent context omitted and tool-result pruning uses a small tail."
                .to_string(),
        );
    }
    lines.push("Run the command again without --preview to apply.".to_string());
    CompactPreview {
        total_messages,
        head_messages: head.len(),
        tail_messages: tail.len(),
        tokens_before: total_tokens,
        tokens_after_prune,
        pruned_tool_results: prepared.pruned_tool_results,
        protected_head: prepared.protected_head,
        protected_tail: prepared.protected_tail,
        partial_effective,
        focus: request.focus.clone(),
        aggressive: request.aggressive,
        lines,
    }
}
