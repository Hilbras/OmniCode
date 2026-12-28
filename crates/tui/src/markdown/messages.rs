//! Chat message bullets and Markdown block spacing rules (old TUI parity).

use ratatui::text::{Line, Span};

use crate::markdown::render::{GUTTER, MESSAGE_INDENT, display_width, render_markdown};
use crate::markdown::style_text::wrap_strings;
use crate::theme::Palette;

/// Render a user message: spacer, `❯ ` bullet in bold roleUser colour, bold
/// body wrapped with the bullet width reserved, continuation lines aligned
/// under the text. Old component width is terminal width minus the two gutter
/// columns, minus the 2-cell bullet.
pub fn render_user_message(text: &str, width: usize, palette: &Palette) -> Vec<Line<'static>> {
    let prefix = format!("{GUTTER}❯ ");
    let prefix_w = display_width(&prefix);
    let content_w = width.saturating_sub(prefix_w + 1).max(1);
    let trimmed = text.trim();
    let wrapped = if trimmed.is_empty() {
        vec![String::new()]
    } else {
        wrap_strings(trimmed, content_w)
    };
    let style = palette.bold(palette.role_user);
    let mut lines = vec![Line::from("")];
    for (idx, row) in wrapped.iter().enumerate() {
        let marker = if idx == 0 {
            prefix.clone()
        } else {
            " ".repeat(prefix_w)
        };
        lines.push(Line::from(vec![
            Span::styled(marker, style),
            Span::styled(row.clone(), style),
        ]));
    }
    lines
}

/// Render an assistant message: spacer, `● ` marker in text colour on the
/// first line, Markdown content in the remaining width, continuation lines
/// indented by the message indent.
pub fn render_assistant_message(text: &str, width: usize, palette: &Palette) -> Vec<Line<'static>> {
    let display_text = text.trim();
    if display_text.is_empty() {
        return Vec::new();
    }
    let first_prefix = format!("{GUTTER}● ");
    let cont_prefix = format!("{GUTTER}{MESSAGE_INDENT}");
    let prefix_w = display_width(&first_prefix);
    let content_w = width.saturating_sub(prefix_w + 1).max(4);
    let rendered = render_markdown(display_text, content_w, palette);
    let mut lines = vec![Line::from("")];
    for (idx, line) in rendered.into_iter().enumerate() {
        let mut spans = Vec::new();
        if idx == 0 {
            spans.push(Span::styled(first_prefix.clone(), palette.fg(palette.text)));
        } else {
            spans.push(Span::raw(cont_prefix.clone()));
        }
        spans.extend(line.spans);
        lines.push(Line::from(spans));
    }
    lines
}
