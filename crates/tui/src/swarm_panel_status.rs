//! Swarm panel total-status line: status derivation, moon spinner prefix,
//! Prompting/Orchestrating/Working labels, proportional phase pip bar.

use ratatui::style::{Color, Style};
use ratatui::text::Span;

use super::swarm_panel_model::{SwarmMember, SwarmPhase, SwarmProgress, collapse_whitespace};
use super::swarm_panel_text::{spans_width, truncate_spans};
use crate::theme::Palette;

const STATUS_BAR_CHAR: char = '━';
const TOTAL_STATUS_BAR_GAP: usize = 2;
const PROMPTING_TEXT_TRAILING_GAP: usize = 1;
const ACTIVITY_SPINNER_PLACEHOLDER: &str = "  ";
const ORCHESTRATING_LABEL: &str = "Orchestrating…";
const PROMPTING_LABEL: &str = "Prompting…";
const WORKING_LABEL: &str = "Working…";
const COMPLETED_LABEL: &str = "Completed.";
const FAILED_LABEL: &str = "Failed.";
const ABORTED_LABEL: &str = "Aborted.";
const SUSPENDED_LABEL: &str = "Rate limited…";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TotalStatus {
    Working,
    Completed,
    Suspended,
    Failed,
    Aborted,
}

pub(super) fn total_status(panel: &SwarmProgress) -> TotalStatus {
    if panel.force_aborted {
        return TotalStatus::Aborted;
    }
    let has_active = panel.members.iter().any(|member| {
        matches!(
            member.phase,
            SwarmPhase::Pending | SwarmPhase::Queued | SwarmPhase::Suspended | SwarmPhase::Running
        )
    });
    if !has_active && !panel.members.is_empty() {
        if panel
            .members
            .iter()
            .any(|member| member.phase == SwarmPhase::Cancelled)
        {
            return TotalStatus::Aborted;
        }
        if panel
            .members
            .iter()
            .any(|member| member.phase == SwarmPhase::Completed)
        {
            return TotalStatus::Completed;
        }
        return TotalStatus::Failed;
    }
    if panel.force_failed {
        return TotalStatus::Failed;
    }
    let has_suspended = panel
        .members
        .iter()
        .any(|member| member.phase == SwarmPhase::Suspended);
    let has_running = panel
        .members
        .iter()
        .any(|member| member.phase == SwarmPhase::Running);
    if has_suspended && !has_running {
        return TotalStatus::Suspended;
    }
    TotalStatus::Working
}

fn status_label(status: TotalStatus) -> &'static str {
    match status {
        TotalStatus::Working => WORKING_LABEL,
        TotalStatus::Completed => COMPLETED_LABEL,
        TotalStatus::Suspended => SUSPENDED_LABEL,
        TotalStatus::Failed => FAILED_LABEL,
        TotalStatus::Aborted => ABORTED_LABEL,
    }
}

fn status_color(status: TotalStatus, palette: &Palette) -> Color {
    match status {
        TotalStatus::Working | TotalStatus::Completed => palette.success,
        TotalStatus::Suspended => palette.text_dim,
        TotalStatus::Failed => palette.error,
        TotalStatus::Aborted => palette.warning,
    }
}

fn label_color(status: TotalStatus, panel: &SwarmProgress, palette: &Palette) -> Color {
    if status == TotalStatus::Working
        && !panel
            .members
            .iter()
            .any(|member| member.phase == SwarmPhase::Completed)
    {
        return palette.primary;
    }
    status_color(status, palette)
}

fn activity_prefix(
    panel: &SwarmProgress,
    status: TotalStatus,
    spinner_text: Option<&str>,
    palette: &Palette,
) -> Vec<Span<'static>> {
    if panel.tool_active {
        return spinner_text
            .map(|text| Span::raw(text.to_string()))
            .into_iter()
            .collect();
    }
    let mark = match status {
        TotalStatus::Completed => Some("✓"),
        TotalStatus::Failed => Some("✗"),
        TotalStatus::Aborted => Some("⊘"),
        TotalStatus::Working | TotalStatus::Suspended => None,
    };
    match mark {
        Some(mark) => vec![Span::styled(
            format!(" {mark}"),
            Style::default().fg(status_color(status, palette)),
        )],
        None => vec![Span::raw(ACTIVITY_SPINNER_PLACEHOLDER)],
    }
}

pub(super) fn render_status_line(
    panel: &SwarmProgress,
    width: usize,
    spinner_text: Option<&str>,
    palette: &Palette,
) -> Vec<Span<'static>> {
    let status = total_status(panel);
    let prefix = activity_prefix(panel, status, spinner_text, palette);
    let prefix_width = spans_width(&prefix);
    let content_width = width.saturating_sub(prefix_width);
    let mut line = prefix;
    if status == TotalStatus::Working && !panel.input_complete {
        let prompt_template = collapse_whitespace(&panel.prompt_template);
        if panel.items_started || prompt_template.is_empty() {
            line.push(Span::styled(
                format!(" {ORCHESTRATING_LABEL}"),
                palette.fg(palette.primary),
            ));
        } else {
            line.push(Span::styled(
                format!(" {PROMPTING_LABEL}"),
                palette.fg(palette.primary),
            ));
            append_prompting_text(&mut line, &prompt_template, content_width, palette);
        }
        return truncate_spans(line, width);
    }
    let label = status_label(status);
    line.push(Span::styled(
        format!(" {label}"),
        palette.fg(label_color(status, panel, palette)),
    ));
    if status == TotalStatus::Working && panel.input_complete && !panel.members.is_empty() {
        let label_width = 1 + label.chars().count();
        let bar_width = content_width
            .saturating_sub(label_width)
            .saturating_sub(TOTAL_STATUS_BAR_GAP);
        if bar_width > 0 {
            line.push(Span::raw(" ".repeat(TOTAL_STATUS_BAR_GAP)));
            line.extend(render_pip_bar(&panel.members, bar_width, palette));
        }
    }
    truncate_spans(line, width)
}

fn append_prompting_text(
    line: &mut Vec<Span<'static>>,
    prompt: &str,
    content_width: usize,
    palette: &Palette,
) {
    let label_width = 1 + PROMPTING_LABEL.chars().count();
    let available_prompt_width = content_width
        .saturating_sub(label_width)
        .saturating_sub(PROMPTING_TEXT_TRAILING_GAP);
    let separator =
        if crate::markdown::display_width(prompt) <= available_prompt_width.saturating_sub(1) {
            " "
        } else {
            "  "
        };
    let prompt_room = available_prompt_width.saturating_sub(separator.len());
    if prompt_room > 0 {
        line.push(Span::raw(separator));
        line.push(Span::styled(
            truncate_start_width(prompt, prompt_room),
            palette.fg(palette.text_dim),
        ));
    }
}

fn render_pip_bar(members: &[SwarmMember], width: usize, palette: &Palette) -> Vec<Span<'static>> {
    let width = width.max(1);
    const ORDER: [&str; 6] = [
        "completed",
        "working",
        "suspended",
        "queued",
        "cancelled",
        "failed",
    ];
    let mut counts = [0usize; 6];
    for member in members {
        let phase = match member.phase {
            SwarmPhase::Pending | SwarmPhase::Queued => "queued",
            SwarmPhase::Suspended => "suspended",
            SwarmPhase::Running => "working",
            SwarmPhase::Completed => "completed",
            SwarmPhase::Failed => "failed",
            SwarmPhase::Cancelled => "cancelled",
        };
        if let Some(pos) = ORDER.iter().position(|entry| *entry == phase) {
            counts[pos] += 1;
        }
    }
    let entries: Vec<(&str, usize)> = ORDER
        .iter()
        .zip(counts)
        .filter(|(_, count)| *count > 0)
        .map(|(phase, count)| (*phase, count))
        .collect();
    if entries.is_empty() {
        return vec![Span::styled(
            STATUS_BAR_CHAR.to_string().repeat(width),
            palette.fg(palette.text_muted),
        )];
    }
    let counts: Vec<usize> = entries.iter().map(|(_, count)| *count).collect();
    let widths = allocate_segment_widths(&counts, width);
    let mut spans = Vec::new();
    for ((phase, _), segment_width) in entries.into_iter().zip(widths) {
        if segment_width == 0 {
            continue;
        }
        let color = match phase {
            "completed" => palette.success,
            "working" => palette.primary,
            "suspended" | "queued" => palette.text_muted,
            "failed" => palette.error,
            "cancelled" => palette.warning,
            _ => palette.text_muted,
        };
        spans.push(Span::styled(
            STATUS_BAR_CHAR.to_string().repeat(segment_width),
            palette.fg(color),
        ));
    }
    spans
}

fn allocate_segment_widths(counts: &[usize], width: usize) -> Vec<usize> {
    let total: usize = counts.iter().sum();
    if total == 0 || width == 0 {
        return vec![0; counts.len()];
    }
    let exact: Vec<f64> = counts
        .iter()
        .map(|count| (*count as f64 * width as f64) / total as f64)
        .collect();
    let mut widths: Vec<usize> = exact.iter().map(|value| value.floor() as usize).collect();
    let mut remaining = width.saturating_sub(widths.iter().sum::<usize>());
    let mut order: Vec<(usize, f64)> = exact
        .iter()
        .enumerate()
        .map(|(index, value)| (index, value - value.floor()))
        .collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (index, _) in order {
        if remaining == 0 {
            break;
        }
        widths[index] += 1;
        remaining -= 1;
    }
    widths
}

fn truncate_start_width(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if crate::markdown::display_width(text) <= width {
        return text.to_string();
    }
    if width == 1 {
        return "…".to_string();
    }
    let target = width - 1;
    let mut tail = String::new();
    let mut used = 0usize;
    for ch in text.chars().rev() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + cw > target {
            break;
        }
        tail.insert(0, ch);
        used += cw;
    }
    format!("…{tail}")
}
