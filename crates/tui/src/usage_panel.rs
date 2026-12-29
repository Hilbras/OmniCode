//! `/usage` — session token usage, context window and session stats, rendered
//! in the old `UsagePanelComponent` box.

use omnicode_sdk::events::SdkEvent;
use omnicode_sdk::tools::goal::GoalStatus;
use ratatui::text::{Line, Span};

use crate::theme::Palette;

/// Old `UsagePanelComponent`: a `╭ Title ───╮` box with a 2-column left
/// margin and 1-space side padding around the content lines.
pub fn usage_box(
    content: Vec<Line<'static>>,
    title: &str,
    width: usize,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let inner = width.saturating_sub(6).max(8);
    crate::goal_ui::usage_box_lines(title, &content, inner, palette, width)
}

/// Aggregated token usage from `assistant_message` usage payloads (old
/// `SessionUsage.byModel`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsageTotals {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub requests: u64,
    pub turns_started: u64,
    pub turns_completed: u64,
    pub turns_cancelled: u64,
    pub last_turn_ms: Option<u64>,
    pub first_turn_at: Option<i64>,
}

impl UsageTotals {
    pub fn from_events(events: &[SdkEvent]) -> Self {
        let mut t = Self::default();
        for event in events {
            match event.kind.as_str() {
                "prompt_submitted" => t.turns_started += 1,
                "assistant_message" => {
                    if let Some(usage) = event.payload.get("usage") {
                        let g = |k: &str| usage.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
                        t.input += g("input_tokens");
                        t.output += g("output_tokens");
                        t.cache_read += g("cache_read_tokens");
                        t.cache_write += g("cache_write_tokens");
                    }
                    t.requests += 1;
                }
                "note" => {
                    if let Some(outcome) =
                        event.payload.get("turn_outcome").and_then(|v| v.as_str())
                    {
                        match outcome {
                            "cancelled" => t.turns_cancelled += 1,
                            _ => t.turns_completed += 1,
                        }
                    }
                }
                _ => {}
            }
        }
        t
    }

    pub fn total_input(&self) -> u64 {
        self.input + self.cache_read + self.cache_write
    }

    pub fn total_tokens(&self) -> u64 {
        self.total_input() + self.output
    }
}

/// Old `renderProgressBar` (`█` / `░`, 20 cells).
pub fn progress_bar(ratio: f64, width: usize) -> String {
    let clamped = if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let filled = (clamped * width as f64).round() as usize;
    format!(
        "{}{}",
        "█".repeat(filled.min(width)),
        "░".repeat(width.saturating_sub(filled))
    )
}

/// Old `ratioSeverity`: >= .85 danger, >= .5 warn, else ok.
pub fn ratio_severity(ratio: f64) -> u8 {
    if ratio >= 0.85 {
        2
    } else if ratio >= 0.5 {
        1
    } else {
        0
    }
}

/// Old `usagePercent`: ceiling percentage clamped 0..=100.
pub fn usage_percent(used: u64, max: u64) -> u64 {
    if max == 0 {
        return 0;
    }
    (((used as f64 / max as f64) * 100.0).ceil() as u64).min(100)
}

fn severity_color(sev: u8, palette: &Palette) -> ratatui::style::Color {
    match sev {
        2 => palette.error,
        1 => palette.warning,
        _ => palette.success,
    }
}

/// Old `buildUsageReportLines` contents (without the box) for this session.
pub fn usage_report_lines(
    events: &[SdkEvent],
    model: &str,
    context_tokens: u64,
    max_context_tokens: u64,
    palette: &Palette,
) -> Vec<Line<'static>> {
    usage_report_lines_with_budgets(
        events,
        model,
        context_tokens,
        max_context_tokens,
        None,
        palette,
    )
}

/// `/usage` report including configured `[budgets]` limits and optional cost.
pub fn usage_report_lines_with_budgets(
    events: &[SdkEvent],
    model: &str,
    context_tokens: u64,
    max_context_tokens: u64,
    budgets: Option<&omnicode_config::ResolvedBudgetsConfig>,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let totals = UsageTotals::from_events(events);
    let accent = |s: String| Span::styled(s, palette.bold(palette.primary));
    let value = |s: String| Span::styled(s, palette.fg(palette.text));
    let muted = |s: String| Span::styled(s, palette.fg(palette.text_dim));
    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(accent("Session usage".to_string())));
    if totals.requests == 0 {
        lines.push(Line::from(muted(
            "  No token usage recorded yet.".to_string(),
        )));
    } else {
        let model_label = if model.is_empty() { "model" } else { model };
        lines.push(Line::from(format!(
            "  {}  input {}  output {}  total {}",
            model_label,
            crate::footer::format_token_count(totals.total_input()),
            crate::footer::format_token_count(totals.output),
            crate::footer::format_token_count(totals.total_tokens()),
        )));
        if totals.total_input() > 0 {
            let rate = (totals.cache_read as f64 / totals.total_input() as f64) * 100.0;
            lines.push(Line::from(format!(
                "  {}  {}% {}",
                "cache hit",
                rate.round() as u64,
                "of input tokens"
            )));
        }
    }
    // Session stats section.
    if totals.turns_started > 0 || totals.turns_completed + totals.turns_cancelled > 0 {
        lines.push(Line::from(""));
        lines.push(Line::from(accent("Session stats".to_string())));
        let failed = totals.turns_cancelled;
        let parts = if failed > 0 {
            format!("{} turns  ·  {} cancelled", totals.turns_started, failed)
        } else {
            format!("{} turns", totals.turns_started)
        };
        lines.push(Line::from(format!("  Turns  {parts}")));
    }
    // Context window section.
    lines.push(Line::from(""));
    lines.push(Line::from(accent("Context window".to_string())));
    if max_context_tokens > 0 {
        let ratio = context_tokens as f64 / max_context_tokens as f64;
        let bar = progress_bar(ratio, 20);
        let sev = ratio_severity(ratio.clamp(0.0, 1.0));
        let pct = format!("{}%", usage_percent(context_tokens, max_context_tokens));
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(bar, palette.fg(severity_color(sev, palette))),
            Span::raw(format!("  {pct:>6}  ")),
            muted(format!(
                "({} / {})",
                crate::footer::format_token_count(context_tokens),
                crate::footer::format_token_count(max_context_tokens)
            )),
        ]));
    } else {
        lines.push(Line::from(vec![
            Span::raw("  "),
            value(format!(
                "{} used  ",
                crate::footer::format_token_count(context_tokens)
            )),
            muted("(no context window declared — set one with /context)".to_string()),
        ]));
    }
    // Budgets section (configured `[budgets]` limits and optional pricing).
    if let Some(budgets) = budgets {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let budget_lines = omnicode_sdk::usage::budget_lines(budgets, events, now_ms);
        if !budget_lines.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(accent("Budgets".to_string())));
            for line in budget_lines {
                lines.push(Line::from(line));
            }
        }
        if let Some(pricing) = budgets.pricing.filter(|p| !p.is_empty()) {
            let cost = omnicode_sdk::usage::usage_totals(events).cost_usd(&pricing);
            lines.push(Line::from(format!("  estimated cost: ${:.4}", cost)));
        }
    }
    lines
}

/// Goal-aware helper reused by `/usage`: whether any goal state is live.
pub fn has_live_goal(status: Option<GoalStatus>) -> bool {
    status.is_some_and(GoalStatus::is_live)
}
