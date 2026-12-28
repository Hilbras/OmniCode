//! Rotating footer + working tips: smooth weighted round-robin over the old
//! TUI's 21 tips, rotating every 10 seconds.

/// One rotating toolbar tip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolbarTip {
    pub text: &'static str,
    pub solo: bool,
    pub priority: u32,
}

const fn tip(text: &'static str) -> ToolbarTip {
    ToolbarTip {
        text,
        solo: false,
        priority: 1,
    }
}

const fn solo(text: &'static str, priority: u32) -> ToolbarTip {
    ToolbarTip {
        text,
        solo: true,
        priority,
    }
}

const fn prio(text: &'static str, priority: u32) -> ToolbarTip {
    ToolbarTip {
        text,
        solo: false,
        priority,
    }
}

/// Subset shown as the activity-pane tip while the agent is working.
pub const WORKING_TIPS: &[ToolbarTip] = &[
    solo(
        "ctrl-s to add guidance without waiting for the turn to finish",
        2,
    ),
    prio(
        "/tasks to check progress and status for background tasks",
        2,
    ),
    prio("/init: generate AGENTS.md", 2),
    solo(
        "/plugins: manage plugins — try the \"Omnicode Datasource\" for reliable financial, economic, and academic data",
        3,
    ),
    solo(
        "ask Omnicode to schedule tasks, e.g. \"remind me at 5pm\"",
        3,
    ),
    solo("/sessions to browse and resume earlier sessions", 1),
    solo("/goal for multi-step work with a clear finish line", 2),
    solo(
        "/goal next to queue follow-up work while the current goal keeps running",
        1,
    ),
    solo("/web: use the Web UI for a better experience", 1),
    prio("@: mention files", 2),
    prio("! to run a shell command", 2),
];

/// All 21 old footer tips (working tips + idle tips).
pub const ALL_TIPS: &[ToolbarTip] = &[
    WORKING_TIPS[0],
    WORKING_TIPS[1],
    WORKING_TIPS[2],
    WORKING_TIPS[3],
    WORKING_TIPS[4],
    WORKING_TIPS[5],
    WORKING_TIPS[6],
    WORKING_TIPS[7],
    WORKING_TIPS[8],
    WORKING_TIPS[9],
    WORKING_TIPS[10],
    tip("shift+enter: newline"),
    tip("ctrl+c: cancel"),
    tip("/theme to switch the terminal UI theme"),
    tip("/auto when you want Omnicode to handle approvals and keep going unattended"),
    tip("/yolo to skip most approvals for trusted batch work, only use it in repos you trust"),
    tip("/help: show commands"),
    prio("/compact compresses context when it gets long", 2),
    prio(
        "ctrl-o to hide or reveal tool output switching between a clean chat view and full execution details",
        2,
    ),
    prio(
        "shift-tab to Plan mode to review the approach before Omnicode edits files.",
        2,
    ),
    prio("/model: switch model", 2),
];

pub const TIP_ROTATE_INTERVAL_MS: u64 = 10_000;
const TIP_SEPARATOR: &str = " | ";

/// Smooth weighted round-robin (nginx SWRR), identical to old `buildWeightedTips`.
pub fn build_weighted_tips(tips: &[ToolbarTip]) -> Vec<ToolbarTip> {
    let mut items: Vec<(ToolbarTip, i64, i64)> = tips
        .iter()
        .map(|t| (*t, t.priority.max(1) as i64, 0))
        .collect();
    let total: i64 = items.iter().map(|(_, w, _)| *w).sum();
    let mut seq = Vec::with_capacity(total.max(0) as usize);
    for _ in 0..total {
        let mut best = 0usize;
        for i in 0..items.len() {
            items[i].2 += items[i].1;
            if items[i].2 > items[best].2 {
                best = i;
            }
        }
        items[best].2 -= total;
        seq.push(items[best].0);
    }
    seq
}

fn rotation(tips: &[ToolbarTip]) -> Vec<ToolbarTip> {
    build_weighted_tips(tips)
}

/// Primary + optional paired tip for a rotation index.
pub fn tips_for_index(tips: &[ToolbarTip], index: u64) -> (String, Option<String>) {
    let rotation = rotation(tips);
    if rotation.is_empty() {
        return (String::new(), None);
    }
    let n = rotation.len();
    let current = rotation[(index % n as u64) as usize];
    if n == 1 || current.solo {
        return (current.text.to_string(), None);
    }
    let next = rotation[((index + 1) % n as u64) as usize];
    if next.solo || next.text == current.text {
        return (current.text.to_string(), None);
    }
    (
        current.text.to_string(),
        Some(format!("{}{TIP_SEPARATOR}{}", current.text, next.text)),
    )
}

/// Current footer tip, choosing the paired variant when it fits `width`.
pub fn footer_tip_for(now_ms: u64, width: usize) -> String {
    let index = now_ms / TIP_ROTATE_INTERVAL_MS;
    let (primary, pair) = tips_for_index(ALL_TIPS, index);
    if let Some(pair) = pair
        && pair.chars().count() <= width
    {
        return pair;
    }
    primary
}

/// Current working tip for the activity pane.
pub fn working_tip_for(now_ms: u64) -> String {
    let rotation = rotation(WORKING_TIPS);
    if rotation.is_empty() {
        return String::new();
    }
    let index = (now_ms / TIP_ROTATE_INTERVAL_MS) as usize % rotation.len();
    rotation[index].text.to_string()
}

/// Next rotation boundary in ms (>=1).
pub fn next_rotation_in(now_ms: u64) -> u64 {
    TIP_ROTATE_INTERVAL_MS - (now_ms % TIP_ROTATE_INTERVAL_MS)
}
