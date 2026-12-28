//! Footer/status bar (old `FooterComponent` layout).

use ratatui::text::{Line, Span};

use crate::state::AppState;
use crate::theme::Palette;

/// Two-line footer: slots + weighted rotating tip (10 s cadence) on line 1,
/// context on line 2.
pub fn footer_lines(state: &AppState, width: usize, palette: &Palette) -> Vec<Line<'static>> {
    footer_lines_at(state, width, palette, 0)
}

/// Footer at an explicit wall-clock ms (used by the event loop + tests).
///
/// Old TUI layout:
///   line 1: `<mode>` (warning bold only for Ask When Needed / Never Ask)
///           `  <model>[ thinking…]`  `  <short cwd>`  `  <git badge>`
///           ... right-aligned `ctrl+o expand|collapse | <tip>` or `<tip>`
///   line 2: `<transient hint>` (warning bold, left) + `context: N%` (right)
pub fn footer_lines_at(
    state: &AppState,
    width: usize,
    palette: &Palette,
    now_ms: u64,
) -> Vec<Line<'static>> {
    footer_lines_full(state, width, palette, now_ms, None, None)
}

/// Full footer render with transient hint + expand hint (old `FooterComponent`).
pub fn footer_lines_full(
    state: &AppState,
    width: usize,
    palette: &Palette,
    now_ms: u64,
    transient_hint: Option<&str>,
    expand_hint: Option<&str>,
) -> Vec<Line<'static>> {
    use omnicode_config::PermissionMode;
    // ── line 1 slots (old order: mode, model, cwd, git, tips) ──
    let mut left_spans: Vec<Span<'static>> = Vec::new();
    let mut left_w = 0usize;
    let push_sep = |spans: &mut Vec<Span<'static>>, w: &mut usize| {
        if *w > 0 {
            spans.push(Span::raw("  "));
            *w += 2;
        }
    };
    // mode: composite badge group (old `modes.join(' ')`): permission badge
    // warning bold only for Ask When Needed / Never Ask, then `plan` (primary
    // bold), `swarm` and `tower` (accent bold). The whole group is one slot.
    let mut modes: Vec<Span<'static>> = Vec::new();
    let mut modes_w = 0usize;
    let push_mode = |text: &str,
                     style: ratatui::style::Style,
                     modes: &mut Vec<Span<'static>>,
                     w: &mut usize| {
        if !modes.is_empty() {
            modes.push(Span::raw(" "));
            *w += 1;
        }
        modes.push(Span::styled(text.to_string(), style));
        *w += text.chars().count();
    };
    match state.permission_mode {
        PermissionMode::Auto => push_mode(
            "Ask When Needed",
            palette.bold(palette.warning),
            &mut modes,
            &mut modes_w,
        ),
        PermissionMode::Yolo => push_mode(
            "Never Ask",
            palette.bold(palette.warning),
            &mut modes,
            &mut modes_w,
        ),
        PermissionMode::Manual => {}
    }
    if state.plan_mode {
        push_mode(
            "plan",
            palette.bold(palette.primary),
            &mut modes,
            &mut modes_w,
        );
    }
    if state.swarm_mode {
        push_mode(
            "swarm",
            palette.bold(palette.accent),
            &mut modes,
            &mut modes_w,
        );
    }
    if state.tower_mode {
        push_mode(
            "tower",
            palette.bold(palette.accent),
            &mut modes,
            &mut modes_w,
        );
    }
    if !modes.is_empty() {
        push_sep(&mut left_spans, &mut left_w);
        left_spans.extend(modes);
        left_w += modes_w;
    }
    // goal badge: `[goal ● active · 4m · 7 turns]` (old `formatGoalBadge`).
    // Only live (active / paused / blocked) goals show a badge.
    if let Some((status, label, _)) = crate::goal_ui::goal_badge_parts(state.goal.as_ref(), now_ms)
    {
        use omnicode_sdk::tools::goal::GoalStatus;
        let dot_color = match status {
            GoalStatus::Active => palette.primary,
            GoalStatus::Blocked => palette.warning,
            _ => palette.text_muted,
        };
        let muted = palette.fg(palette.text_muted);
        let badge_text = format!("[goal ● {label}]");
        let badge_w = badge_text.chars().count();
        push_sep(&mut left_spans, &mut left_w);
        left_spans.push(Span::styled("[goal ".to_string(), muted));
        left_spans.push(Span::styled("●".to_string(), palette.fg(dot_color)));
        left_spans.push(Span::styled(format!(" {label}]"), muted));
        left_w += badge_w;
    }
    let model = if state.model_alias.is_empty() {
        "model: not set".to_string()
    } else {
        let effort = state.thinking_effort.trim();
        if effort.is_empty() || effort == "off" {
            state.model_alias.clone()
        } else if effort == "on" {
            format!("{} thinking", state.model_alias)
        } else {
            format!("{} thinking: {effort}", state.model_alias)
        }
    };
    push_sep(&mut left_spans, &mut left_w);
    left_spans.push(Span::styled(model.clone(), palette.fg(palette.text)));
    left_w += model.chars().count();
    let cwd = shorten_cwd(&state.work_dir);
    if !cwd.is_empty() {
        push_sep(&mut left_spans, &mut left_w);
        left_spans.push(Span::styled(cwd.clone(), palette.fg(palette.text_dim)));
        left_w += cwd.chars().count();
    }
    // git badge (branch only when not a repo or unknown — read cheaply).
    if let Some(branch) = git_branch(&state.work_dir) {
        push_sep(&mut left_spans, &mut left_w);
        left_spans.push(Span::styled(branch.clone(), palette.fg(palette.text_dim)));
        left_w += branch.chars().count();
    }
    // ── right side: optional ctrl+o hint + tip (pair or primary) ──
    let inner = width.saturating_sub(2);
    let remaining = inner.saturating_sub(left_w + 2);
    let (primary, pair) = {
        let index = now_ms / crate::motion_tips::TIP_ROTATE_INTERVAL_MS;
        crate::motion_tips::tips_for_index(crate::motion_tips::ALL_TIPS, index)
    };
    let hint_text = expand_hint.map(|h| format!("ctrl+o {h}"));
    let mut right_spans: Vec<Span<'static>> = Vec::new();
    let mut right_w = 0usize;
    // The rotating tip must never vanish: pick the longest candidate that
    // fits, else clip the primary with an ellipsis. Dropping it made the
    // footer flicker whenever the rotation landed on a long tip.
    let tip_budget = if hint_text.is_some() {
        remaining.saturating_sub(hint_text.as_deref().map_or(0, |h| h.chars().count() + 3))
    } else {
        remaining
    };
    if let Some(hint) = &hint_text {
        right_spans.push(Span::styled(hint.clone(), palette.fg(palette.text_dim)));
        right_w += hint.chars().count();
    }
    if tip_budget >= 8 {
        let pair_fits = pair
            .as_ref()
            .is_some_and(|p| p.chars().count() <= tip_budget);
        if pair_fits {
            if let Some(p) = &pair {
                if right_w > 0 {
                    right_spans.push(Span::styled(
                        " | ".to_string(),
                        palette.fg(palette.text_dim),
                    ));
                    right_w += 3;
                }
                right_spans.push(Span::styled(p.clone(), palette.fg(palette.text_muted)));
                right_w += p.chars().count();
            }
        } else {
            let clipped = clip_tip(&primary, tip_budget);
            if !clipped.is_empty() {
                if right_w > 0 {
                    right_spans.push(Span::styled(
                        " | ".to_string(),
                        palette.fg(palette.text_dim),
                    ));
                    right_w += 3;
                }
                right_w += clipped.chars().count();
                right_spans.push(Span::styled(clipped, palette.fg(palette.text_muted)));
            }
        }
    }
    // Guard: never compose a row wider than the footer (ratatui would wrap
    // it and shift the whole footer, hiding the mode badge).
    while left_w + right_w + 1 > width && right_w > 0 {
        let over = left_w + right_w + 1 - width;
        if !drop_spans_tail(&mut right_spans, over) {
            break;
        }
        right_w = right_w.saturating_sub(over);
    }
    let gap = inner.saturating_sub(left_w + right_w);
    let mut line1_spans = Vec::new();
    line1_spans.push(Span::raw(" "));
    line1_spans.extend(left_spans);
    if right_w > 0 {
        line1_spans.push(Span::raw(" ".repeat(gap.max(1))));
        line1_spans.extend(right_spans);
    }
    // ── line 2: transient hint (warning bold, left) + context (right) ──
    let context = format_context_status(state);
    let ctx_w = context.chars().count();
    let line2 = if let Some(hint) = transient_hint.filter(|h| !h.is_empty()) {
        let max_hint = inner.saturating_sub(ctx_w + 1);
        let shown: String = hint.chars().take(max_hint).collect();
        let pad = inner.saturating_sub(shown.chars().count() + ctx_w);
        Line::from(vec![
            Span::styled(shown, palette.bold(palette.warning)),
            Span::raw(" ".repeat(pad.max(1))),
            Span::styled(context.to_string(), palette.fg(palette.text)),
        ])
    } else {
        let pad = inner.saturating_sub(ctx_w);
        Line::from(vec![
            Span::raw(" ".repeat(pad)),
            Span::styled(context.to_string(), palette.fg(palette.text)),
        ])
    };
    vec![Line::from(line1_spans), line2]
}

/// Old `shortenCwd`: `~` for home, last 3 segments with `…/` prefix.
fn shorten_cwd(path: &std::path::Path) -> String {
    let raw = path.display().to_string();
    let home = std::env::var("HOME").unwrap_or_default();
    let mut work = raw.clone();
    if !home.is_empty() && raw == home {
        return "~".into();
    }
    if !home.is_empty()
        && let Some(rest) = raw.strip_prefix(&(home.clone() + "/"))
    {
        work = format!("~/{rest}");
    }
    let segments: Vec<&str> = work.split('/').filter(|s| !s.is_empty()).collect();
    if segments.len() <= 3 {
        return work;
    }
    format!("…/{}", segments[segments.len() - 3..].join("/"))
}

/// Read the current git branch (cheap `.git/HEAD` parse; `None` outside git).
fn git_branch(work_dir: &std::path::Path) -> Option<String> {
    let mut dir = work_dir.to_path_buf();
    for _ in 0..8 {
        let head = dir.join(".git").join("HEAD");
        if let Ok(text) = std::fs::read_to_string(&head) {
            let text = text.trim();
            if let Some(rest) = text.strip_prefix("ref: refs/heads/") {
                return Some(rest.to_string());
            }
            if text.len() >= 7 && text.chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(text[..7].to_string());
            }
            return None;
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

/// Clip a tip to `budget` cells with a trailing ellipsis.
fn clip_tip(text: &str, budget: usize) -> String {
    if budget == 0 {
        return String::new();
    }
    if text.chars().count() <= budget {
        return text.to_string();
    }
    if budget <= 1 {
        return "…".to_string();
    }
    let cut: String = text.chars().take(budget - 1).collect();
    format!("{cut}…")
}

/// Remove trailing content from spans until `over` cells are gone.
fn drop_spans_tail(spans: &mut Vec<Span<'static>>, over: usize) -> bool {
    let mut remaining = over;
    while remaining > 0 {
        let Some(last) = spans.last_mut() else {
            return false;
        };
        let count = last.content.chars().count();
        if count <= remaining {
            remaining -= count;
            spans.pop();
        } else {
            let keep: String = last.content.chars().take(count - remaining).collect();
            last.content = keep.into();
            remaining = 0;
        }
    }
    true
}

/// Old `formatContextStatus` from `footer.ts`:
///   - window known  → `context: <ceil%>% (<trim(used)>/<trim(max)>)`
///   - window unknown but ratio known → `context: <ceil%>%`
///   - nothing known → `context: 0%`
pub fn format_context_status(state: &AppState) -> String {
    if state.max_context_tokens > 0 {
        let pct = crate::context_cmd::usage_percent(state.context_tokens, state.max_context_tokens);
        return format!(
            "context: {pct}% ({}/{})",
            format_token_count(state.context_tokens),
            format_token_count(state.max_context_tokens)
        );
    }
    let pct = usage_percent_from_ratio(state.context_usage_pct as f64 / 100.0);
    format!("context: {pct}%")
}

/// Old `formatTokenCount` (`usage-format.ts`): `950`, `12.3k`, `950k`, `1.2M`
/// with a redundant `.0` trimmed and whole `k` values when ≥ 100k.
pub fn format_token_count(n: u64) -> String {
    if n >= 1_000 && (n as f64 / 1_000.0).round() >= 1_000.0 {
        return format!("{}M", trim_decimal(n as f64 / 1_000_000.0));
    }
    if n >= 1_000 {
        let k = n as f64 / 1_000.0;
        return if k >= 100.0 {
            format!("{}k", k.round() as u64)
        } else {
            format!("{}k", trim_decimal(k))
        };
    }
    n.to_string()
}

/// Old `trimDecimal`: one decimal place, dropping a redundant `.0`.
fn trim_decimal(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").unwrap_or(&s).to_string()
}

/// Old `usagePercent`: ceil so any non-zero usage shows at least 1%, clamped.
pub fn usage_percent(used: u64, max: u64) -> u64 {
    if max == 0 {
        return 0;
    }
    (((used as f64 / max as f64) * 100.0).ceil() as u64).min(100)
}

/// Old `usagePercentFromRatio` (NaN-safe → 0).
fn usage_percent_from_ratio(ratio: f64) -> u64 {
    if !ratio.is_finite() {
        return 0;
    }
    ((ratio.clamp(0.0, 1.0) * 100.0).ceil() as u64).min(100)
}
