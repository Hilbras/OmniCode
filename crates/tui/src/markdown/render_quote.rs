//! Blockquote rendering: dim italic content inside a `│ ` border, with
//! nested blocks (paragraphs, lists, code, tables, nested quotes) rendered at
//! `width - 2` and lazy continuation lines already folded by the parser.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::markdown::parse::Block;
use crate::markdown::render::render_blocks;
use crate::markdown::style_text::merge;
use crate::theme::Palette;

/// Quote content style: old `quote(italic(text))` = fg textDim + italic.
fn quote_style(palette: &Palette) -> Style {
    Style::default()
        .fg(palette.text_dim)
        .add_modifier(Modifier::ITALIC)
}

/// Border style: old `quoteBorder` = fg textDim (not italic).
fn border_style(palette: &Palette) -> Style {
    Style::default().fg(palette.text_dim)
}

pub(super) fn render_quote(
    blocks: &[Block],
    width: usize,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let content_width = width.saturating_sub(2).max(1);
    let base = quote_style(palette);
    let mut inner = render_blocks(blocks, content_width, palette, base, false);
    // Old renderer drops trailing blank lines from the quote body (a trailing
    // space token is already handled by the outer block spacing).
    while inner.last().is_some_and(is_blank_line) {
        inner.pop();
    }
    let border = border_style(palette);
    inner
        .into_iter()
        .map(|line| quote_line(line, &border))
        .collect()
}

/// Prefix one rendered quote line with `│ ` (or `│` when the body is blank).
fn quote_line(line: Line<'static>, border: &Style) -> Line<'static> {
    let blank = is_blank_line(&line);
    let mut spans: Vec<Span<'static>> = Vec::new();
    if blank {
        spans.push(Span::styled("│", *border));
    } else {
        spans.push(Span::styled("│ ", *border));
    }
    for span in line.spans {
        // Content inside a quote keeps its own colour but inherits the quote
        // foreground/italic only where the inner style leaves it unset.
        let style = merge(quote_base_for_span(span.style, border), span.style);
        spans.push(Span::styled(span.content, style));
    }
    Line::from(spans)
}

/// Keep the quote foreground when the span only sets modifiers; spans that
/// explicitly set a colour (code/link) keep it.
fn quote_base_for_span(span_style: Style, border: &Style) -> Style {
    let mut base = *border;
    base.add_modifier |= Modifier::ITALIC;
    if span_style.fg.is_none() {
        base.fg = border.fg;
    }
    base
}

fn is_blank_line(line: &Line<'static>) -> bool {
    line.spans.iter().all(|s| s.content.trim().is_empty())
}
