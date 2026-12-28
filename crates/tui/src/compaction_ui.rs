//! Compaction block rendering (old `CompactionComponent`): a blinking bullet +
//! `Compacting context…` while running, then `Compaction complete (X → Y tokens)`
//! with an expandable summary, or `Compaction cancelled`.

use ratatui::text::{Line, Span};

use crate::theme::Palette;
use crate::transcript::{CompactionPhase, CompactionView};

pub const BLINK_INTERVAL_MS: u64 = 500;

/// Render one compaction block (old `CompactionComponent.render`).
pub fn compaction_lines(
    view: &CompactionView,
    width: usize,
    palette: &Palette,
    expanded: bool,
    now_ms: u64,
    tip: Option<&str>,
) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = vec![Line::from("")];
    let mut spans: Vec<Span<'static>> = Vec::new();
    match view.phase {
        CompactionPhase::Complete => {
            spans.push(Span::styled("● ", palette.fg(palette.success)));
            spans.push(Span::styled(
                "Compaction complete",
                palette.bold(palette.success),
            ));
            if let (Some(before), Some(after)) = (view.tokens_before, view.tokens_after) {
                spans.push(Span::styled(
                    format!(" ({before} → {after} tokens)"),
                    palette.fg(palette.text_dim),
                ));
            }
            if view.has_summary() {
                spans.push(Span::styled(
                    format!(
                        " (Ctrl-O to {} compaction summary)",
                        if expanded { "hide" } else { "show" }
                    ),
                    palette.fg(palette.text_dim),
                ));
            }
        }
        CompactionPhase::Cancelled => {
            spans.push(Span::styled("● ", palette.fg(palette.warning)));
            spans.push(Span::styled(
                "Compaction cancelled",
                palette.bold(palette.warning),
            ));
        }
        CompactionPhase::Running => {
            // Old blink: the bullet toggles every 500ms.
            let on = (now_ms / BLINK_INTERVAL_MS).is_multiple_of(2);
            spans.push(Span::styled(
                if on { "● " } else { "  " },
                palette.fg(palette.text),
            ));
            spans.push(Span::styled(
                "Compacting context…",
                palette.bold(palette.primary),
            ));
            if let Some(tip) = tip.filter(|t| !t.is_empty()) {
                spans.push(Span::styled(
                    format!(" · Tip: {tip}"),
                    palette.fg(palette.text_dim),
                ));
            }
        }
    }
    // Clip the header to the width.
    let header = clip_spans(spans, width);
    lines.push(Line::from(header));
    // The custom instruction renders dim below the header in every phase.
    if let Some(instruction) = view.instruction.as_deref().filter(|i| !i.trim().is_empty()) {
        for row in crate::markdown::wrap_plain(instruction.trim(), width.saturating_sub(2).max(1)) {
            lines.push(Line::from(Span::styled(
                format!("  {row}"),
                palette.fg(palette.text_dim),
            )));
        }
    }
    // Completed summary, only when expanded (Ctrl+O).
    if expanded
        && view.has_summary()
        && let Some(summary) = &view.summary
    {
        for row in summary.lines() {
            let wrapped = crate::markdown::wrap_plain(row, width.saturating_sub(2).max(1));
            for part in wrapped {
                lines.push(Line::from(Span::styled(
                    format!("  {part}"),
                    palette.fg(palette.text_dim),
                )));
            }
        }
    }
    lines
}

fn clip_spans(spans: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    let mut used = 0usize;
    for span in spans {
        let w = crate::markdown::display_width(&span.content);
        if used + w <= width {
            used += w;
            out.push(span);
        } else {
            let room = width.saturating_sub(used);
            if room > 0 {
                out.push(Span::styled(
                    crate::pages::sessions_time::truncate_right(&span.content, room),
                    span.style,
                ));
            }
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line<'static>]) -> String {
        lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.clone())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn running_renders_label_instruction_and_tip() {
        let palette = Palette::dark();
        let view = CompactionView::running(Some("keep the recent files only".into()));
        let out = text(&compaction_lines(
            &view,
            120,
            &palette,
            false,
            0,
            Some("ctrl+s: steer mid-turn"),
        ));
        assert!(out.contains("Compacting context…"));
        assert!(out.contains("  keep the recent files only"));
        assert!(out.contains("Compacting context… · Tip: ctrl+s: steer mid-turn"));
    }

    #[test]
    fn complete_renders_tokens_and_expand_hint() {
        let palette = Palette::dark();
        let view = CompactionView::complete(
            Some("preserve implementation notes".into()),
            "Compacted transcript summary.".into(),
            120,
            24,
        );
        let collapsed = text(&compaction_lines(&view, 120, &palette, false, 0, None));
        assert!(collapsed.contains("Compaction complete"));
        assert!(collapsed.contains("120 → 24 tokens"));
        assert!(collapsed.contains("Ctrl-O to show compaction summary"));
        assert!(collapsed.contains("preserve implementation notes"));
        assert!(!collapsed.contains("Compacted transcript summary."));
        let expanded = text(&compaction_lines(&view, 120, &palette, true, 0, None));
        assert!(expanded.contains("Ctrl-O to hide compaction summary"));
        assert!(expanded.contains("Compacted transcript summary."));
    }

    #[test]
    fn complete_without_summary_has_no_hint() {
        let palette = Palette::dark();
        let view = CompactionView::complete(None, String::new(), 1000, 500);
        let out = text(&compaction_lines(&view, 120, &palette, false, 0, None));
        assert!(out.contains("Compaction complete"));
        assert!(!out.contains("Ctrl-O"));
        assert!(!out.contains("Tip:"));
    }

    #[test]
    fn cancelled_renders_warning_state() {
        let palette = Palette::dark();
        let view = CompactionView::cancelled(Some("preserve implementation notes".into()));
        let out = text(&compaction_lines(&view, 120, &palette, false, 0, None));
        assert!(out.contains("Compaction cancelled"));
        assert!(out.contains("preserve implementation notes"));
        assert!(!out.contains("Compacting context…"));
    }
}
