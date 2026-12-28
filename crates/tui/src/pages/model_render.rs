//! `/model` picker rendering (width-aware, old tabbed selector layout).

use ratatui::text::{Line, Span};

use crate::pages::model::{MODEL_WARNING, ModelPage, TABS_LABEL};
use crate::pages::model_helpers::{effort_label, provider_label};
use crate::theme::Palette;

/// Render the model picker for the given terminal width.
pub fn render_model_page(page: &ModelPage, width: usize, palette: &Palette) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(vec![
            Span::styled(" Select a model", palette.bold(palette.primary)),
            Span::styled(
                format!(
                    "  {} · ↑↓ navigate · Enter select · Alt+S session-only · Ctrl+R refresh · Esc cancel",
                    TABS_LABEL
                ),
                palette.fg(palette.text_muted),
            ),
        ]));
    lines.push(Line::from(Span::styled(
        format!(" {MODEL_WARNING}"),
        palette.fg(palette.warning),
    )));
    // Tab strip.
    let mut tab_spans: Vec<Span<'static>> = vec![Span::raw(" ")];
    for (i, t) in page.tabs.iter().enumerate() {
        if i > 0 {
            tab_spans.push(Span::styled(" ", palette.fg(palette.text_muted)));
        }
        let label = if i == page.tab {
            format!("[ {t} ]")
        } else {
            format!(" {t} ")
        };
        tab_spans.push(Span::styled(
            label,
            if i == page.tab {
                palette.bold(palette.primary)
            } else {
                palette.fg(palette.text_dim)
            },
        ));
    }
    lines.push(Line::from(tab_spans));
    if !page.query.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(
                " Search: {}  ({} / {})",
                page.query,
                page.filtered.len(),
                page.models.len()
            ),
            palette.fg(palette.text_dim),
        )));
    }
    lines.push(Line::from(""));
    if page.filtered.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No matches",
            palette.fg(palette.text_dim),
        )));
    }
    let page_size = 10usize;
    let start = (page.selected / page_size) * page_size;
    let end = (start + page_size).min(page.filtered.len());
    for pos in start..end {
        let m = &page.models[page.filtered[pos]];
        let sel = pos == page.selected;
        let pointer = if sel { "❯" } else { " " };
        let mut spans = vec![
            Span::styled(format!("  {pointer} "), palette.bold(palette.primary)),
            Span::styled(
                m.name.clone(),
                if sel {
                    palette.bold(palette.primary)
                } else {
                    palette.fg(palette.text)
                },
            ),
            Span::styled(
                format!("   {}", provider_label(&m.provider)),
                palette.fg(palette.text_dim),
            ),
        ];
        if m.alias == page.current {
            spans.push(Span::styled("  ← current", palette.fg(palette.success)));
        }
        lines.push(Line::from(spans));
    }
    let below = page.filtered.len().saturating_sub(end);
    if below > 0 {
        lines.push(Line::from(Span::styled(
            format!("  ▼ {below} more"),
            palette.fg(palette.text_muted),
        )));
    }
    lines.push(Line::from(""));
    if let Some(m) = page.current_choice() {
        let segs = page.segments_for(m);
        let active = page.draft_effort(m);
        let can_switch = segs.len() > 1;
        lines.push(Line::from(Span::styled(
            if can_switch {
                " Thinking  (←→ to switch)".to_string()
            } else {
                " Thinking".to_string()
            },
            palette.fg(palette.text_muted),
        )));
        let mut spans: Vec<Span<'static>> = vec![Span::raw(" ")];
        for s in &segs {
            let label = effort_label(s);
            if *s == active {
                spans.push(Span::styled(
                    format!("[ {label} ]"),
                    palette.bold(palette.primary),
                ));
            } else {
                spans.push(Span::styled(
                    format!("  {label}  "),
                    palette.fg(palette.text),
                ));
            }
            spans.push(Span::raw(" "));
        }
        lines.push(Line::from(spans));
    }
    if !page.notice.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(" {}", page.notice),
            palette.fg(palette.warning),
        )));
    }
    lines.push(Line::from(Span::styled(
        "─".repeat(width.max(1)),
        palette.fg(palette.primary),
    )));
    lines
}
