//! Swarm panel model types (`SwarmProgress`, `SwarmMember`, `SwarmPhase`).
//!
//! Mirrors the old `AgentSwarmProgressComponent` state needed for parity:
//! per-member ticks/timestamps (progress estimator + terminal fill animation),
//! bounded streaming text, and exact terminal label retention on cancel.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwarmPhase {
    Pending,
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
    Suspended,
}

impl SwarmPhase {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

/// Old `MAX_LATEST_MODEL_CHARS` / `MAX_FINAL_OUTPUT_LABEL_CHARS` bounds (in
/// chars; rendering applies display-width truncation per cell).
pub const MAX_LATEST_TEXT_CHARS: usize = 2000;
pub const MAX_FINAL_LABEL_CHARS: usize = 400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmMember {
    pub index: u32,
    pub item: Option<String>,
    pub agent_id: Option<String>,
    pub phase: SwarmPhase,
    pub is_resume: bool,
    /// Raw estimator ticks (tool calls started; start counts as 1).
    pub ticks: u32,
    pub started_at_ms: Option<u64>,
    pub paused_at_ms: Option<u64>,
    pub paused_duration_ms: u64,
    pub tool_call_times_ms: Vec<u64>,
    pub seen_tool_call_ids: Vec<String>,
    pub terminal_at_ms: Option<u64>,
    /// Rolling streaming text (bounded tail).
    pub latest_text: String,
    pub completed_text: Option<String>,
    pub failure_text: Option<String>,
    /// Label captured when cancelled (old `cancelledLabelText`).
    pub cancelled_label: Option<String>,
}

impl SwarmMember {
    pub fn new(index: u32, item: Option<String>, is_resume: bool) -> Self {
        Self {
            index,
            item,
            agent_id: None,
            phase: SwarmPhase::Pending,
            is_resume,
            ticks: 0,
            started_at_ms: None,
            paused_at_ms: None,
            paused_duration_ms: 0,
            tool_call_times_ms: Vec::new(),
            seen_tool_call_ids: Vec::new(),
            terminal_at_ms: None,
            latest_text: String::new(),
            completed_text: None,
            failure_text: None,
            cancelled_label: None,
        }
    }

    pub fn id(&self) -> String {
        format!("{:03}", self.index)
    }

    /// Old `runningCellLabelText`: last non-empty streamed line, else item,
    /// else `Running`.
    pub fn running_label(&self) -> String {
        let latest = latest_non_empty_line(&self.latest_text);
        if !latest.is_empty() {
            return latest;
        }
        let item = collapse_whitespace(self.item.as_deref().unwrap_or(""));
        if !item.is_empty() {
            return item;
        }
        "Running".to_string()
    }

    /// True when the old `needsEstimate` guard applies (pending, unstarted
    /// cancelled, and text-rendered queued cells skip estimation).
    pub(super) fn needs_estimate(&self, render_text: bool) -> bool {
        !(self.phase == SwarmPhase::Pending
            || (self.phase == SwarmPhase::Cancelled && self.ticks == 0)
            || (render_text && self.phase == SwarmPhase::Queued && self.ticks == 0))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmProgress {
    pub tool_call_id: String,
    pub description: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub prompt_template: String,
    /// Accumulated raw streaming tool arguments (old `streamingArguments`).
    pub streaming_args: String,
    pub input_complete: bool,
    pub items_started: bool,
    pub tool_active: bool,
    pub force_failed: bool,
    pub force_aborted: bool,
    pub members: Vec<SwarmMember>,
}

impl SwarmProgress {
    pub fn is_active(&self) -> bool {
        self.tool_active || self.members.iter().any(|m| !m.phase.is_terminal())
    }
}

pub(super) fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn latest_non_empty_line(text: &str) -> String {
    text.lines()
        .rev()
        .map(collapse_whitespace)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

pub(super) fn cap_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

/// Old `normalizeFinalOutputText` (collapse whitespace + cap; no failure
/// prefix stripping) for completed summaries.
pub(super) fn normalize_completed_label(text: &str) -> Option<String> {
    let normalized = collapse_whitespace(text);
    if normalized.is_empty() {
        None
    } else {
        Some(cap_chars(&normalized, MAX_FINAL_LABEL_CHARS))
    }
}

/// Normalize a failure/error label (nested swarm failure extraction,
/// whitespace collapse, prefix strip, cap) matching old `normalizeFailureText`.
pub(super) fn normalize_label(text: &str) -> Option<String> {
    let nested = nested_swarm_failure_text(text);
    let normalized = collapse_whitespace(nested.as_deref().unwrap_or(text));
    let normalized = strip_swarm_prefix(&normalized);
    if normalized.is_empty() {
        None
    } else {
        Some(cap_chars(&normalized, MAX_FINAL_LABEL_CHARS))
    }
}

fn strip_swarm_prefix(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("agent_swarm:") else {
        return text.trim().to_string();
    };
    let after_prefix = rest.len();
    let original = &text[text.len() - after_prefix..];
    let trimmed = original.trim_start();
    let lower_trimmed = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower_trimmed.strip_prefix("failed") {
        return trimmed[trimmed.len() - rest.len()..].trim().to_string();
    }
    if let Some(rest) = lower_trimmed.strip_prefix("completed") {
        return trimmed[trimmed.len() - rest.len()..].trim().to_string();
    }
    trimmed.trim().to_string()
}

fn nested_swarm_failure_text(text: &str) -> Option<String> {
    if text.contains("<agent_swarm_result") || text.contains("\n[agent ") {
        let rows = super::swarm_panel_parse::parse_result_rows(text);
        if let Some(body) = rows
            .into_iter()
            .find(|row| row.outcome == "failed")
            .map(|row| row.body)
            .filter(|body| !body.trim().is_empty())
        {
            return Some(nested_swarm_failure_text(&body).unwrap_or(body));
        }
    }
    let collapsed = collapse_whitespace(text).to_ascii_lowercase();
    if collapsed.starts_with("agent_swarm: failed") || collapsed.starts_with("agent_swarm:failed") {
        let marker = "subagent error:";
        if let Some(index) = text.find(marker) {
            let rest = &text[index + marker.len()..];
            let end = rest.find("\n[agent ").unwrap_or(rest.len());
            let body = rest[..end].trim().to_string();
            if !body.is_empty() {
                return Some(nested_swarm_failure_text(&body).unwrap_or(body));
            }
        }
    }
    None
}
