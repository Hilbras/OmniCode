//! Swarm panel cell rendering: braille progress bars, terminal fill animation,
//! compact/text cell layouts and exact phase labels.

use ratatui::style::{Color, Style};
use ratatui::text::Span;

use super::swarm_panel_estimator as est;
use super::swarm_panel_layout::GridLayout;
use super::swarm_panel_model::{
    SwarmMember, SwarmPhase, collapse_whitespace, latest_non_empty_line, normalize_label,
};
use super::swarm_panel_text::{darken, spans_width, truncate_spans, truncate_width};
use crate::theme::Palette;

const BRAILLE_EMPTY: char = '⣀';
const BRAILLE_RIGHT_COLUMN_FULL: char = '⢸';
const BRAILLE_LEVELS: [char; 7] = ['⣀', '⣄', '⣤', '⣦', '⣶', '⣷', '⣿'];
const COMPLETE_FILL_MS: u64 = 360;

const ABORTED_LABEL: &str = "Aborted.";

pub(super) fn render_cell(
    member: &SwarmMember,
    all: &[SwarmMember],
    layout: GridLayout,
    now_ms: u64,
    palette: &Palette,
) -> Vec<Span<'static>> {
    let width = layout.cell_width;
    let id = Span::styled(member.id(), palette.fg(palette.primary));
    if member.phase == SwarmPhase::Pending {
        let label = member
            .item
            .as_deref()
            .map(collapse_whitespace)
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "Queued…".to_string());
        return pending_cell(id, &label, width, palette);
    }
    if member.phase == SwarmPhase::Cancelled && member.ticks == 0 {
        return unstarted_cancelled_cell(id, member, width, palette);
    }
    if layout.render_text && member.phase == SwarmPhase::Queued && member.ticks == 0 {
        return pending_cell(id, "Queued…", width, palette);
    }
    let prior = est::prior(all);
    let display_ticks = if member.needs_estimate(layout.render_text) {
        if member.phase == SwarmPhase::Running {
            est::display_ticks(
                member,
                prior.as_ref(),
                (layout.bar_cells * 7) as f64,
                now_ms,
            )
        } else {
            member.ticks as f64
        }
    } else {
        0.0
    };
    let phase_elapsed = phase_elapsed_ms(member, now_ms);
    let bar = braille_bar(
        member,
        layout.bar_cells,
        display_ticks,
        phase_elapsed,
        palette,
    );
    let mut spans = vec![id, Span::raw(" ")];
    spans.extend(bar);
    if !layout.render_text {
        if let Some(mark) = compact_terminal_mark(member, palette) {
            spans.push(mark);
        }
        return truncate_spans(spans, width);
    }
    spans.push(Span::raw(" "));
    let prefix_width = spans_width(&spans);
    let label_width = width.saturating_sub(prefix_width).max(1);
    spans.extend(render_cell_label(member, label_width, palette));
    truncate_spans(spans, width)
}

fn pending_cell(
    id: Span<'static>,
    label: &str,
    width: usize,
    palette: &Palette,
) -> Vec<Span<'static>> {
    let prefix_width = crate::markdown::display_width(&id.content) + 1;
    let label_width = width.saturating_sub(prefix_width).max(1);
    let mut spans = vec![
        id,
        Span::raw(" "),
        Span::styled(
            truncate_width(label, label_width),
            palette.fg(palette.text_dim),
        ),
    ];
    truncate_spans(std::mem::take(&mut spans), width)
}

fn unstarted_cancelled_cell(
    id: Span<'static>,
    member: &SwarmMember,
    width: usize,
    palette: &Palette,
) -> Vec<Span<'static>> {
    let label_width = width
        .saturating_sub(crate::markdown::display_width(&id.content) + 1)
        .max(1);
    let mut spans = vec![id, Span::raw(" ")];
    spans.extend(cancelled_label_spans(member, label_width, palette));
    truncate_spans(spans, width)
}

fn render_cell_label(member: &SwarmMember, width: usize, palette: &Palette) -> Vec<Span<'static>> {
    match member.phase {
        SwarmPhase::Running => {
            let label = member.running_label();
            vec![Span::styled(
                truncate_width(&label, width),
                palette.fg(palette.text_dim),
            )]
        }
        SwarmPhase::Failed => {
            if let Some(text) = member.failure_text.as_deref() {
                let label = format!("✗ {text}");
                vec![Span::styled(
                    truncate_width(&label, width),
                    palette.fg(palette.error),
                )]
            } else {
                vec![Span::styled(
                    "Failed".to_string(),
                    palette.fg(palette.error),
                )]
            }
        }
        SwarmPhase::Completed => {
            let text = member
                .completed_text
                .clone()
                .or_else(|| normalize_label(&latest_non_empty_line(&member.latest_text)));
            let label = match text {
                Some(text) if !text.is_empty() => format!("✓ {text}"),
                _ => "✓".to_string(),
            };
            vec![Span::styled(
                truncate_width(&label, width),
                palette.fg(palette.success),
            )]
        }
        SwarmPhase::Cancelled => cancelled_label_spans(member, width, palette),
        SwarmPhase::Pending | SwarmPhase::Queued => {
            vec![Span::styled(
                "Queued…".to_string(),
                palette.fg(palette.text_dim),
            )]
        }
        SwarmPhase::Suspended => {
            vec![Span::styled(
                "Rate limited…".to_string(),
                palette.fg(palette.text_dim),
            )]
        }
    }
}

fn cancelled_label_spans(
    member: &SwarmMember,
    width: usize,
    palette: &Palette,
) -> Vec<Span<'static>> {
    let label = member.cancelled_label.as_deref().unwrap_or(ABORTED_LABEL);
    let mark_style = palette.fg(palette.warning);
    let label_color = darken(palette.warning, 0.72, 0.72, 0.72);
    let mark_width = 2; // "⊘ "
    let available = width.saturating_sub(mark_width).max(1);
    vec![
        Span::styled("⊘ ", mark_style),
        Span::styled(truncate_width(label, available), palette.fg(label_color)),
    ]
}

fn compact_terminal_mark(member: &SwarmMember, palette: &Palette) -> Option<Span<'static>> {
    match member.phase {
        SwarmPhase::Completed => Some(Span::styled("✓".to_string(), palette.fg(palette.success))),
        SwarmPhase::Failed => Some(Span::styled("✗".to_string(), palette.fg(palette.error))),
        SwarmPhase::Cancelled => Some(Span::styled("⊘".to_string(), palette.fg(palette.warning))),
        _ => None,
    }
}

fn phase_elapsed_ms(member: &SwarmMember, now_ms: u64) -> u64 {
    if matches!(member.phase, SwarmPhase::Completed | SwarmPhase::Failed) {
        member
            .terminal_at_ms
            .map(|at| now_ms.saturating_sub(at))
            .unwrap_or(0)
    } else {
        0
    }
}

pub(super) fn braille_bar(
    member: &SwarmMember,
    bar_cells: usize,
    display_ticks: f64,
    phase_elapsed_ms: u64,
    palette: &Palette,
) -> Vec<Span<'static>> {
    let width = bar_cells.max(1);
    let bracket = Style::default().fg(palette.text_muted);
    if member.phase == SwarmPhase::Pending {
        return Vec::new();
    }
    let inner = match member.phase {
        SwarmPhase::Failed => {
            let red_cells = (completed_display_ticks(member.ticks as f64, width, phase_elapsed_ms)
                / 7.0)
                .ceil() as usize;
            let placeholder = darken(palette.error, 0.75, 0.25, 0.25);
            accumulated_braille_bar(
                member.ticks as f64,
                width,
                palette.error,
                palette.text_dim,
                |cell| {
                    if cell < red_cells {
                        placeholder
                    } else {
                        palette.text_dim
                    }
                },
            )
        }
        SwarmPhase::Completed => {
            let ticks = completed_display_ticks(member.ticks as f64, width, phase_elapsed_ms);
            accumulated_braille_bar(ticks, width, palette.success, palette.text_dim, |_| {
                palette.text_dim
            })
        }
        SwarmPhase::Cancelled => accumulated_braille_bar(
            member.ticks as f64,
            width,
            palette.warning,
            palette.text_dim,
            |_| palette.warning,
        ),
        SwarmPhase::Running => accumulated_braille_bar(
            display_ticks,
            width,
            palette.success,
            palette.text_dim,
            |_| palette.text_dim,
        ),
        SwarmPhase::Queued | SwarmPhase::Suspended | SwarmPhase::Pending => {
            accumulated_braille_bar(
                display_ticks,
                width,
                palette.text_dim,
                palette.text_dim,
                |_| palette.text_dim,
            )
        }
    };
    let mut spans = vec![Span::styled("[".to_string(), bracket)];
    spans.extend(inner);
    spans.push(Span::styled("]".to_string(), bracket));
    spans
}

fn completed_display_ticks(ticks: f64, width: usize, phase_elapsed_ms: u64) -> f64 {
    let full = (width * 7) as f64;
    if ticks >= full {
        return full;
    }
    let fill =
        (phase_elapsed_ms.min(COMPLETE_FILL_MS) as f64 / COMPLETE_FILL_MS as f64).clamp(0.0, 1.0);
    (ticks + (full - ticks) * fill).min(full).ceil()
}

fn accumulated_braille_bar(
    ticks: f64,
    width: usize,
    filled: Color,
    default_empty: Color,
    empty_color: impl Fn(usize) -> Color,
) -> Vec<Span<'static>> {
    let width = width.max(1);
    let cycle_size = width * 7;
    let safe_ticks = ticks.max(0.0).ceil() as usize;
    let completed_cycles = safe_ticks / cycle_size;
    let cycle_ticks = safe_ticks % cycle_size;
    let active_cells = if cycle_ticks == 0 {
        0
    } else {
        cycle_ticks.div_ceil(7)
    };
    let separator =
        (completed_cycles > 0 && active_cells > 0 && active_cells < width).then_some(active_cells);
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut pending = String::new();
    let mut pending_color: Option<Color> = None;
    let mut push = |ch: char, color: Color, spans: &mut Vec<Span<'static>>| {
        if pending_color != Some(color) {
            if let Some(prev) = pending_color {
                spans.push(Span::styled(
                    std::mem::take(&mut pending),
                    Style::default().fg(prev),
                ));
            }
            pending_color = Some(color);
        }
        pending.push(ch);
    };
    for cell in 0..width {
        if separator == Some(cell) {
            push(BRAILLE_RIGHT_COLUMN_FULL, filled, &mut spans);
            continue;
        }
        let cell_start = cell * 7;
        let count_this_cycle = if cycle_ticks > cell_start {
            (cycle_ticks - cell_start).min(7)
        } else {
            0
        };
        let count = if count_this_cycle > 0 {
            count_this_cycle
        } else if completed_cycles > 0 {
            7
        } else {
            0
        };
        let (ch, color) = if count == 0 {
            (BRAILLE_EMPTY, empty_color(cell))
        } else {
            (BRAILLE_LEVELS[count - 1], filled)
        };
        push(ch, color, &mut spans);
    }
    if let Some(prev) = pending_color
        && !pending.is_empty()
    {
        spans.push(Span::styled(pending, Style::default().fg(prev)));
    }
    let _ = default_empty;
    spans
}
