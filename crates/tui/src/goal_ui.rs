//! Goal-mode rendering helpers: the goal status box (old
//! `GoalStatusMessageComponent` + `UsagePanelComponent` layout), lifecycle
//! markers, the completion card, the footer badge, and goal replay.

use ratatui::text::{Line, Span};

use omnicode_sdk::tools::goal;
use omnicode_sdk::tools::goal::{
    GoalBudgetReport, GoalSnapshot, GoalState, GoalStatus, format_badge_elapsed,
    format_goal_elapsed,
};

use crate::theme::Palette;

/// Status tone of a goal lifecycle marker (old `GoalMarkerComponent` tones).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalTone {
    Primary,
    Warning,
    Success,
    Dim,
}

/// Goal box title: ` Goal · active `.
pub fn goal_panel_title(status: GoalStatus) -> String {
    format!(" Goal · {} ", status.as_str())
}

/// Old `buildGoalReportLines` wrapped in the UsagePanel box.
pub fn goal_panel_lines(
    goal: &GoalSnapshot,
    width: usize,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let inner = width.saturating_sub(6).max(8);
    let content = goal_report_lines(goal, inner, palette);
    usage_box_lines(
        " Goal · active "
            .replace("active", goal.status.as_str())
            .as_str(),
        &content,
        inner,
        palette,
        width,
    )
}

/// The `UsagePanelComponent` box: `╭ Title ────╮` / `│ content │` / `╰───╯`
/// with a 2-column left margin (old `LEFT_MARGIN = 2`, `SIDE_PADDING = 1`).
pub fn usage_box_lines(
    title: &str,
    content: &[Line<'static>],
    inner: usize,
    palette: &Palette,
    width: usize,
) -> Vec<Line<'static>> {
    let border = palette.fg(palette.primary);
    let pad = "  ";
    let title_str: String = title.chars().take(inner).collect();
    let title_w = crate::markdown::display_width(&title_str);
    let dash_len = (inner + 2).saturating_sub(title_w);
    let mut out = vec![Line::from(vec![
        Span::raw(pad),
        Span::styled("╭".to_string(), border),
        Span::styled(title_str, palette.bold(palette.primary)),
        Span::styled("─".repeat(dash_len), border),
        Span::styled("╮".to_string(), border),
    ])];
    for line in content {
        let text_w: usize = line
            .spans
            .iter()
            .map(|s| crate::markdown::display_width(&s.content))
            .sum();
        let fill = inner.saturating_sub(text_w);
        let mut spans = vec![
            Span::raw(pad),
            Span::styled("│".to_string(), border),
            Span::raw(" "),
        ];
        spans.extend(line.spans.iter().cloned());
        spans.push(Span::raw(" ".repeat(fill)));
        spans.push(Span::raw(" "));
        spans.push(Span::styled("│".to_string(), border));
        let mut row = Line::from(spans);
        if width > 0 {
            // Clip to width by rebuilding spans.
            let mut used = 0usize;
            let mut clipped: Vec<Span<'static>> = Vec::new();
            for span in row.spans.drain(..) {
                let w = crate::markdown::display_width(&span.content);
                if used + w <= width {
                    used += w;
                    clipped.push(span);
                } else {
                    let room = width.saturating_sub(used);
                    let text = crate::pages::sessions_time::truncate_right(&span.content, room);
                    clipped.push(Span::styled(text, span.style));
                    break;
                }
            }
            row = Line::from(clipped);
        }
        out.push(row);
    }
    out.push(Line::from(vec![
        Span::raw(pad),
        Span::styled("╰".to_string(), border),
        Span::styled("─".repeat(inner + 2), border),
        Span::styled("╯".to_string(), border),
    ]));
    out
}

const LABEL_WIDTH: usize = 11;

/// Old `buildGoalReportLines`.
pub fn goal_report_lines(
    goal: &GoalSnapshot,
    wrap_width: usize,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let status_color = match goal.status {
        GoalStatus::Active => palette.primary,
        GoalStatus::Complete => palette.success,
        GoalStatus::Blocked => palette.warning,
        GoalStatus::Paused => palette.text_dim,
    };
    let value = |s: String| Span::styled(s, palette.fg(palette.text));
    let muted = |s: String| Span::styled(s, palette.fg(palette.text_dim));
    let is_complete = goal.status == GoalStatus::Complete;
    let reason = goal.terminal_reason.as_deref().filter(|r| !r.is_empty());
    let show_reason = (goal.status == GoalStatus::Paused && reason.is_some())
        || goal.status == GoalStatus::Blocked
        || is_complete;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let bq_width = wrap_width.saturating_sub(2).max(1);
    for row in wrap_goal_text(&goal.objective, bq_width, 6) {
        lines.push(Line::from(vec![
            Span::styled("▌".to_string(), palette.fg(status_color)),
            Span::raw(" "),
            value(row),
        ]));
    }
    if let Some(criterion) = &goal.completion_criterion {
        for row in wrap_goal_text(&format!("✓ {criterion}"), bq_width, 3) {
            lines.push(Line::from(vec![
                Span::styled("▌".to_string(), palette.fg(status_color)),
                Span::raw(" "),
                muted(row),
            ]));
        }
    }
    lines.push(Line::from(""));
    let row = |label: &str, val: Vec<Span<'static>>| -> Line<'static> {
        let mut spans = vec![muted(format!("{label:<LABEL_WIDTH$}"))];
        spans.extend(val);
        Line::from(spans)
    };
    if show_reason {
        let mut spans = vec![Span::styled(
            goal.status.as_str().to_string(),
            palette.fg(status_color),
        )];
        if let Some(reason) = reason {
            spans.push(muted(format!(" — {reason}")));
        }
        lines.push(row("Status", spans));
    }
    lines.push(row(
        "Running",
        vec![value(format_goal_elapsed(goal.wall_clock_ms))],
    ));
    lines.push(row("Turns", vec![value(format!("{}", goal.turns_used))]));
    lines.push(row(
        "Tokens",
        vec![value(crate::footer::format_token_count(goal.tokens_used))],
    ));
    if !is_complete {
        match format_stop_row(goal) {
            Some(stop) => lines.push(row("Stop", vec![value(stop)])),
            None => lines.push(Line::from(muted(
                "No stop condition — runs until evaluated complete.".to_string(),
            ))),
        }
    }
    lines
}

/// Old `formatStopRow`: the configured hard stop(s), or None when unbounded.
pub fn format_stop_row(goal: &GoalSnapshot) -> Option<String> {
    let GoalBudgetReport {
        turn_budget,
        token_budget,
        wall_clock_budget_ms,
        ..
    } = &goal.budget;
    let mut parts = Vec::new();
    if let Some(turns) = turn_budget {
        parts.push(format!("after {turns} turns ({}/{turns})", goal.turns_used));
    }
    if let Some(tokens) = token_budget {
        parts.push(format!(
            "at {} tokens",
            crate::footer::format_token_count(*tokens)
        ));
    }
    if let Some(ms) = wall_clock_budget_ms {
        parts.push(format!("after {}", format_goal_elapsed(*ms)));
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn wrap_goal_text(text: &str, width: usize, max_lines: usize) -> Vec<String> {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let rows = crate::markdown::wrap_plain(&single, width.max(1));
    if rows.len() <= max_lines {
        return rows;
    }
    let mut clipped: Vec<String> = rows.into_iter().take(max_lines).collect();
    if let Some(last) = clipped.last_mut() {
        *last = format!("{}…", last.trim_end());
    }
    clipped
}

/// Footer goal badge pieces (old `formatGoalBadge`): `[goal ● active · 4m · 7 turns]`.
/// Returns `(label, dot_tone, muted)` text parts only; None when no live goal.
pub fn goal_badge_parts(
    goal: Option<&GoalState>,
    now_ms: u64,
) -> Option<(GoalStatus, String, String)> {
    let goal = goal?;
    if !goal.status.is_live() {
        return None;
    }
    let wall = goal.live_wall_clock_ms(now_ms);
    let turns = match goal.budget_limits.turn_budget {
        Some(limit) => format!("{}/{limit} turns", goal.turns_used),
        None => format!(
            "{} {}",
            goal.turns_used,
            if goal.turns_used == 1 {
                "turn"
            } else {
                "turns"
            }
        ),
    };
    let label = format!(
        "{} · {} · {}",
        goal.status.as_str(),
        format_badge_elapsed(wall),
        turns
    );
    Some((goal.status, label, String::new()))
}

/// Old `buildGoalCompletionMessage` text (markdown).
pub fn goal_completion_text(goal: &GoalSnapshot) -> String {
    let head = match goal.terminal_reason.as_deref().filter(|r| !r.is_empty()) {
        Some(reason) => format!("✓ Goal complete — {reason}."),
        None => "✓ Goal complete.".to_string(),
    };
    let turns = format!(
        "{} turn{}",
        goal.turns_used,
        if goal.turns_used == 1 { "" } else { "s" }
    );
    let stats = format!(
        "Worked {turns} over {}, using {} tokens.",
        format_goal_elapsed(goal.wall_clock_ms),
        crate::footer::format_token_count(goal.tokens_used)
    );
    format!("{head}\n{stats}")
}

/// Lifecycle marker headline (old `buildGoalMarker` / `pausedHeadline` /
/// `resumedHeadline`).
pub fn lifecycle_marker(
    status: GoalStatus,
    reason: Option<&str>,
    actor: Option<&str>,
) -> Option<String> {
    match status {
        GoalStatus::Paused => Some(paused_headline(reason, actor)),
        GoalStatus::Active => Some(resumed_headline(actor)),
        GoalStatus::Blocked => Some("Goal blocked".to_string()),
        GoalStatus::Complete => None,
    }
}

fn paused_headline(reason: Option<&str>, actor: Option<&str>) -> String {
    if reason == Some("Paused after interruption") {
        return "Goal paused due to user's interruption".to_string();
    }
    if actor == Some("user") {
        return "Goal paused by the user.".to_string();
    }
    if let Some(reason) = reason {
        if let Some(rest) = reason.strip_prefix("Paused ") {
            let lower = rest
                .chars()
                .next()
                .map(|c| c.to_lowercase().collect::<String>() + &rest[c.len_utf8()..])
                .unwrap_or_default();
            return format!("Goal paused {lower}");
        }
        if !reason.is_empty() {
            return format!("Goal paused: {reason}");
        }
    }
    if actor == Some("model") {
        return "Goal paused by the agent.".to_string();
    }
    "Goal paused".to_string()
}

fn resumed_headline(actor: Option<&str>) -> String {
    match actor {
        Some("user") => "Goal resumed by the user.",
        Some("model") => "Goal resumed by the agent.",
        _ => "Goal resumed",
    }
    .to_string()
}

/// Parse a goal snapshot out of a durable event payload (for replay).
pub fn snapshot_from_event(payload: &serde_json::Value) -> Option<GoalSnapshot> {
    let state = goal::goal_from_payload(payload)?;
    Some(state.snapshot(omnicode_kernel_now_ms()))
}

fn omnicode_kernel_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Actor string of a durable goal event payload (`model` default).
pub fn event_actor(payload: &serde_json::Value) -> omnicode_sdk::tools::goal::GoalActor {
    use omnicode_sdk::tools::goal::GoalActor;
    match payload.get("actor").and_then(|v| v.as_str()) {
        Some("user") => GoalActor::User,
        Some("runtime") => GoalActor::Runtime,
        Some("system") => GoalActor::System,
        _ => GoalActor::Model,
    }
}
