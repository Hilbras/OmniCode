//! Shared styled-span width/truncation helpers + color darkening for the
//! swarm panel renderer.

use ratatui::style::Color;
use ratatui::text::Span;

pub(super) fn spans_width(spans: &[Span<'_>]) -> usize {
    spans
        .iter()
        .map(|span| crate::markdown::display_width(&span.content))
        .sum()
}

pub(super) fn truncate_spans(spans: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    if width == 0 {
        return Vec::new();
    }
    let total = spans_width(&spans);
    if total <= width {
        return spans;
    }
    // Old `truncateToWidth` default ellipsis is three ASCII dots ("...");
    // when the budget is narrower than the ellipsis it clips the ellipsis
    // itself to the available cells.
    if width <= 3 {
        return vec![Span::raw(".".repeat(width))];
    }
    let target = width - 3;
    let mut out = Vec::new();
    let mut used = 0usize;
    for span in spans {
        let span_width = crate::markdown::display_width(&span.content);
        if used + span_width <= target {
            used += span_width;
            out.push(span);
            continue;
        }
        let remaining = target.saturating_sub(used);
        if remaining > 0 {
            let piece = take_width(&span.content, remaining);
            if !piece.is_empty() {
                out.push(Span::styled(piece, span.style));
            }
        }
        break;
    }
    out.push(Span::raw("..."));
    out
}

pub(super) fn pad_spans(mut spans: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    let used = spans_width(&spans);
    if used < width {
        spans.push(Span::raw(" ".repeat(width - used)));
    }
    spans
}

pub(super) fn truncate_width(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if crate::markdown::display_width(text) <= width {
        return text.to_string();
    }
    if width == 1 {
        return "…".to_string();
    }
    let mut out = take_width(text, width - 1);
    out.push('…');
    out
}

pub(super) fn take_width(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + cw > width {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out
}

pub(super) fn darken(color: Color, r: f32, g: f32, b: f32) -> Color {
    match color {
        Color::Rgb(red, green, blue) => Color::Rgb(
            (red as f32 * r).round().clamp(0.0, 255.0) as u8,
            (green as f32 * g).round().clamp(0.0, 255.0) as u8,
            (blue as f32 * b).round().clamp(0.0, 255.0) as u8,
        ),
        other => other,
    }
}
