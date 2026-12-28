//! Block-level rendering: headings, paragraphs, code, quotes, rules, tables.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::markdown::highlight::highlight_code;
use crate::markdown::parse::Block;
use crate::markdown::render::with_modifier;
use crate::markdown::style_text::{StyledText, parse_runs, wrap_runs};
use crate::theme::Palette;

/// Render one block (lists and space tokens are handled by the caller).
pub(super) fn render_block(
    block: &Block,
    width: usize,
    palette: &Palette,
    base: Style,
) -> Vec<Line<'static>> {
    match block {
        Block::Heading { level, text } => render_heading(*level, text, width, palette, base),
        Block::Paragraph(text) => render_paragraph(text, width, palette, base),
        Block::Code { lang, lines } => render_code(lang, lines, width, palette),
        Block::Quote(inner) => crate::markdown::render_quote::render_quote(inner, width, palette),
        Block::Rule => vec![Line::from(Span::styled(
            "─".repeat(width.min(80)),
            Style::default().fg(palette.border),
        ))],
        Block::Table { headers, rows, raw } => {
            crate::markdown::table::render_table(headers, rows, raw, width, palette, base)
        }
        Block::List(_) | Block::Space => Vec::new(),
    }
}

/// Headings: h1 bold+underline, h2+ bold; `#` prefixes stripped for every
/// level (old app theme); inline formatting preserved; soft newlines kept.
fn render_heading(
    level: u8,
    text: &str,
    width: usize,
    palette: &Palette,
    base: Style,
) -> Vec<Line<'static>> {
    let mut style = with_modifier(base, ratatui::style::Modifier::BOLD);
    if level == 1 {
        style = with_modifier(style, ratatui::style::Modifier::UNDERLINED);
    }
    let runs = parse_runs(text, palette, style);
    let mut out = Vec::new();
    for part in split_hard_breaks(&runs) {
        out.extend(wrap_runs(&part, width, "", ""));
    }
    if out.is_empty() {
        out.push(Line::from(""));
    }
    out
}

/// Paragraph: inline formatting, soft line breaks preserved as separate lines
/// (old marked text tokens keep `\n`; each line wraps independently).
fn render_paragraph(
    text: &str,
    width: usize,
    palette: &Palette,
    base: Style,
) -> Vec<Line<'static>> {
    let runs = parse_runs(text, palette, base);
    let mut out = Vec::new();
    for part in split_hard_breaks(&runs) {
        out.extend(wrap_runs(&part, width, "", ""));
    }
    if out.is_empty() {
        out.push(Line::from(""));
    }
    out
}

/// Split styled runs at hard newlines (paragraph soft breaks / list tails).
fn split_hard_breaks(runs: &[StyledText]) -> Vec<Vec<StyledText>> {
    let mut parts: Vec<Vec<StyledText>> = vec![Vec::new()];
    for run in runs {
        let mut start = 0usize;
        for (idx, ch) in run.text.char_indices() {
            if ch == '\n' {
                if idx > start {
                    parts
                        .last_mut()
                        .unwrap()
                        .push(StyledText::new(run.text[start..idx].to_string(), run.style));
                }
                parts.push(Vec::new());
                start = idx + 1;
            }
        }
        if start < run.text.len() {
            parts
                .last_mut()
                .unwrap()
                .push(StyledText::new(run.text[start..].to_string(), run.style));
        }
    }
    parts
}

/// Fenced code: muted ```` ```lang ```` fence, two-space indented highlighted
/// lines (each wrapped at width), closing ```` ``` ```` in muted.
fn render_code(
    lang: &str,
    lines: &[String],
    width: usize,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let border = Style::default().fg(palette.text_muted);
    let mut out = vec![Line::from(Span::styled(format!("```{lang}"), border))];
    let code = lines.join("\n");
    let rows = if lang.trim().is_empty() {
        crate::markdown::highlight::plain_lines(&code, palette)
    } else {
        highlight_code(&code, lang, palette)
    };
    // Old renderer: each code row is `  ` + content, then the whole rendered
    // line is wrapped to the block width (continuation rows have no indent).
    for mut runs in rows {
        runs.insert(0, StyledText::new("  ", Style::default()));
        if runs.len() == 1 {
            out.push(Line::from(""));
            continue;
        }
        out.extend(wrap_runs(&runs, width.max(1), "", ""));
    }
    out.push(Line::from(Span::styled("```", border)));
    out
}
