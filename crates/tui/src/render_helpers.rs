//! Render helpers: scroll-to-end pill compositing, cell clipping, transcript
//! styling and the skill-activation card.

use ratatui::text::{Line, Span};

use crate::app::TranscriptKind;

/// Composite the centered scroll-to-end pill over `line` (old
/// `compositeTuiLine`): keep the base content left of the pill, replace the
/// pill's column span with the pill (padded to its width), and keep whatever
/// base content lies to its right.
pub(crate) fn composite_indicator(
    line: &Line<'static>,
    width: usize,
    pill: &str,
    style: ratatui::style::Style,
) -> Line<'static> {
    let pill_w = crate::markdown::display_width(pill);
    if pill_w == 0 || width == 0 {
        return line.clone();
    }
    let column = width.saturating_sub(pill_w) / 2;
    let mut spans: Vec<Span<'static>> = Vec::new();
    // Take base content up to `column` cells.
    let mut taken = 0usize;
    for span in &line.spans {
        if taken >= column {
            break;
        }
        let sw = crate::markdown::display_width(&span.content);
        if taken + sw <= column {
            spans.push(span.clone());
            taken += sw;
        } else {
            let piece = take_cells(&span.content, column - taken);
            taken += crate::markdown::display_width(&piece);
            spans.push(Span::styled(piece, span.style));
        }
    }
    if taken < column {
        spans.push(Span::raw(" ".repeat(column - taken)));
    }
    spans.push(Span::styled(pill.to_string(), style));
    // Keep base content after the pill region.
    let skip = column + pill_w;
    let mut skipped = 0usize;
    for span in &line.spans {
        let sw = crate::markdown::display_width(&span.content);
        if skipped + sw <= skip {
            skipped += sw;
            continue;
        }
        let start = skip.saturating_sub(skipped);
        let piece = drop_cells(&span.content, start);
        skipped += sw;
        if !piece.is_empty() {
            spans.push(Span::styled(piece, span.style));
        }
    }
    Line::from(spans)
}

/// First `cells` display cells of `text`.
pub(crate) fn take_cells(text: &str, cells: usize) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + cw > cells {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out
}

/// `text` with the first `cells` display cells removed.
pub(crate) fn drop_cells(text: &str, cells: usize) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used < cells {
            if used + cw > cells {
                // Partial wide character at the cut: restart with spaces.
                out.push(' ');
            }
            used += cw;
            continue;
        }
        out.push(ch);
    }
    out
}

pub(crate) fn transcript_style(
    kind: &TranscriptKind,
    p: &crate::theme::Palette,
) -> ratatui::style::Style {
    match kind {
        TranscriptKind::Error => p.fg(p.error),
        TranscriptKind::Notice => p.fg(p.warning),
        TranscriptKind::User => p.bold(p.text_strong),
        TranscriptKind::Assistant => p.fg(p.text_strong),
        TranscriptKind::Thinking => p.italic(p.text_dim),
        TranscriptKind::Tool(_) => p.fg(p.text_dim),
        TranscriptKind::Subagent(_) => p.fg(p.text_dim),
        TranscriptKind::Task(_) => p.fg(p.text_dim),
        TranscriptKind::Cron(_) => p.fg(p.text),
        TranscriptKind::Info => p.fg(p.text_dim),
        TranscriptKind::ShellInput(_) => p.fg(p.shell_mode),
        TranscriptKind::ShellOutput { .. } => p.fg(p.text_dim),
        TranscriptKind::SwarmMarker { .. } => p.fg(p.success),
        TranscriptKind::SwarmPanel(_) => p.fg(p.text_dim),
        TranscriptKind::SkillActivated { .. } => p.bold(p.primary),
        TranscriptKind::GoalPanel(_) | TranscriptKind::GoalComplete(_) => p.fg(p.text),
        TranscriptKind::Compaction(_) => p.fg(p.text_dim),
        TranscriptKind::PlanBox(_) => p.fg(p.text),
        TranscriptKind::BackgroundAgent(_) => p.fg(p.text_dim),
        TranscriptKind::Status(_) => p.fg(p.text),
        TranscriptKind::GoalSet => p.bold(p.primary),
        TranscriptKind::GoalMarker { tone, .. } => match tone {
            crate::app::GoalTone::Warning => p.fg(p.warning),
            crate::app::GoalTone::Primary => p.fg(p.primary),
            crate::app::GoalTone::Success => p.fg(p.success),
            crate::app::GoalTone::Dim => p.fg(p.text_dim),
        },
    }
}

/// Skill activation card (old `SkillActivationComponent`): a spacer, a
/// `▶ Activated skill: <name>` header (primary prefix, roleUser name), and a
/// dim indented args preview clipped to 200 chars.
pub(crate) fn render_skill_activated(
    name: &str,
    args: Option<&str>,
    width: usize,
    p: &crate::theme::Palette,
) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from("")];
    let mut spans = vec![
        Span::styled(crate::markdown::render::GUTTER, p.bold(p.primary)),
        Span::styled("▶ Activated skill: ", p.bold(p.primary)),
        Span::styled(name.to_string(), p.bold(p.role_user)),
    ];
    let used: usize = spans.iter().map(|s| s.content.chars().count()).sum();
    if used > width {
        // Clip through the shared head-clip helper.
        let room = width.saturating_sub(2);
        let head: String = format!("{}{}", "▶ Activated skill: ", name)
            .chars()
            .take(room)
            .collect();
        spans = vec![
            Span::styled(crate::markdown::render::GUTTER, p.bold(p.primary)),
            Span::styled(head, p.bold(p.role_user)),
        ];
    }
    lines.push(Line::from(spans));
    if let Some(args) = args.map(str::trim).filter(|a| !a.is_empty()) {
        let preview = if args.chars().count() > 200 {
            format!("{}…", args.chars().take(200).collect::<String>())
        } else {
            args.to_string()
        };
        for row in crate::markdown::wrap_plain(&preview, width.saturating_sub(3).max(8)) {
            lines.push(Line::from(Span::styled(
                format!("{}{}", "  ", row),
                p.fg(p.text_dim),
            )));
        }
    }
    lines
}
