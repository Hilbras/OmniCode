//! Styled inline text model and display-width-aware wrapping.
//!
//! The old TUI renderer produced ANSI strings and wrapped them with an
//! ANSI-aware tokenizer. Here spans carry a ratatui `Style` and wrapping works
//! on display cells, preserving styles across line breaks, CJK break points
//! and style nesting (bold around code, links inside headings, …).

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

use crate::markdown::inline::{Inline, parse_inline};
use crate::theme::Palette;

/// A styled text run.
#[derive(Debug, Clone)]
pub struct StyledText {
    pub text: String,
    pub style: Style,
}

impl StyledText {
    pub fn new(text: impl Into<String>, style: Style) -> Self {
        Self {
            text: text.into(),
            style,
        }
    }
}

/// Terminal cell width of a string (unicode-width; CJK/emoji are 2 cells).
pub fn cell_width(text: &str) -> usize {
    text.chars().map(|c| c.width().unwrap_or(0)).sum()
}

/// Combine an outer context style with an inner overlay: inner foreground /
/// background win and modifiers add up (old chalk nesting: inner styles only
/// reset what they set; the surrounding style is re-applied afterwards).
pub fn merge(outer: Style, inner: Style) -> Style {
    let mut out = outer;
    if inner.fg.is_some() {
        out.fg = inner.fg;
    }
    if inner.bg.is_some() {
        out.bg = inner.bg;
    }
    out.add_modifier |= inner.add_modifier;
    out
}

/// Replace foreground while keeping modifiers (old `chalk.hex` inside a
/// styled wrapper only changes the colour).
pub fn with_fg(style: Style, fg: ratatui::style::Color) -> Style {
    let mut out = style;
    out.fg = Some(fg);
    out
}

/// Convert parsed inline nodes into styled runs under `base` styling.
pub fn inline_runs(nodes: &[Inline], palette: &Palette, base: Style) -> Vec<StyledText> {
    let mut out = Vec::new();
    push_runs(nodes, palette, base, &mut out);
    out
}

fn push_runs(nodes: &[Inline], palette: &Palette, style: Style, out: &mut Vec<StyledText>) {
    for node in nodes {
        match node {
            Inline::Text(t) => out.push(StyledText::new(t.clone(), style)),
            Inline::Break => out.push(StyledText::new("\n", style)),
            Inline::Strong(children) => {
                let s = merge(style, Style::default().add_modifier(Modifier::BOLD));
                push_runs(children, palette, s, out);
            }
            Inline::Em(children) => {
                let s = merge(style, Style::default().add_modifier(Modifier::ITALIC));
                push_runs(children, palette, s, out);
            }
            Inline::Strike(children) => {
                let s = merge(style, Style::default().add_modifier(Modifier::CROSSED_OUT));
                push_runs(children, palette, s, out);
            }
            // Old theme: inline code only sets the primary foreground; nested
            // bold/italic/underline from the context stay active.
            Inline::Code(text) => {
                let s = with_fg(style, palette.primary);
                out.push(StyledText::new(text.clone(), s));
            }
            Inline::Link { children, url } => {
                let link_style = merge(
                    with_fg(style, palette.primary),
                    Style::default().add_modifier(Modifier::UNDERLINED),
                );
                push_runs(children, palette, link_style, out);
                let raw_label = flatten_text(children);
                let href_cmp = url.strip_prefix("mailto:").unwrap_or(url);
                if raw_label.trim() == url.trim() || raw_label.trim() == href_cmp {
                    continue;
                }
                let url_style = with_fg(style, palette.text_muted);
                out.push(StyledText::new(format!(" ({url})"), url_style));
            }
        }
    }
}

/// Plain text of a parsed inline tree (labels, link equality, width checks).
pub fn flatten_text(nodes: &[Inline]) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Inline::Text(t) | Inline::Code(t) => out.push_str(t),
            Inline::Break => out.push('\n'),
            Inline::Strong(c)
            | Inline::Em(c)
            | Inline::Strike(c)
            | Inline::Link { children: c, .. } => out.push_str(&flatten_text(c)),
        }
    }
    out
}

/// Parse `text` and build styled runs under `base`.
pub fn parse_runs(text: &str, palette: &Palette, base: Style) -> Vec<StyledText> {
    inline_runs(&parse_inline(text), palette, base)
}

/// Visible width of styled runs.
pub fn runs_width(runs: &[StyledText]) -> usize {
    runs.iter().map(|r| cell_width(&r.text)).sum()
}

/// Plain visible text of styled runs (for table width math / word splits).
pub fn runs_text(runs: &[StyledText]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

fn is_cjk_break(ch: char) -> bool {
    let cp = ch as u32;
    (0x2E80..=0x9FFF).contains(&cp)
        || (0xAC00..=0xD7AF).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0x20000..=0x3FFFD).contains(&cp)
        || (0x3040..=0x30FF).contains(&cp)
        || (0x31F0..=0x31FF).contains(&cp)
}

#[derive(Debug, Clone)]
struct Token {
    text: String,
    style: Style,
    is_space: bool,
    hard_break: bool,
}

/// Split styled runs into wrap tokens (old `splitIntoTokensWithAnsi`):
/// runs of spaces, runs of other characters, every CJK character its own
/// breakable token; newlines become hard breaks.
fn tokenize(runs: &[StyledText]) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    for run in runs {
        let mut current = String::new();
        let mut kind: Option<bool> = None; // Some(space?)
        for ch in run.text.chars() {
            if ch == '\n' {
                flush_tokens(&mut tokens, &mut current, &mut kind, run.style);
                tokens.push(Token {
                    text: String::new(),
                    style: run.style,
                    is_space: false,
                    hard_break: true,
                });
                continue;
            }
            if is_cjk_break(ch) {
                flush_tokens(&mut tokens, &mut current, &mut kind, run.style);
                tokens.push(Token {
                    text: ch.to_string(),
                    style: run.style,
                    is_space: false,
                    hard_break: false,
                });
                continue;
            }
            let space = ch == ' ';
            if kind.is_some_and(|k| k != space) {
                flush_tokens(&mut tokens, &mut current, &mut kind, run.style);
            }
            kind = Some(space);
            current.push(ch);
        }
        flush_tokens(&mut tokens, &mut current, &mut kind, run.style);
    }
    tokens
}

pub(crate) fn push_run(out: &mut Vec<StyledText>, text: &str, style: Style) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.style == style
    {
        last.text.push_str(text);
        return;
    }
    out.push(StyledText::new(text, style));
}

fn flush_tokens(
    tokens: &mut Vec<Token>,
    current: &mut String,
    kind: &mut Option<bool>,
    style: Style,
) {
    if current.is_empty() {
        return;
    }
    tokens.push(Token {
        text: std::mem::take(current),
        style,
        is_space: kind.unwrap_or(false),
        hard_break: false,
    });
    *kind = None;
}

pub(crate) fn push_span(spans: &mut Vec<Span<'static>>, text: &str, style: Style) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.style == style
    {
        let merged = format!("{}{}", last.content, text);
        last.content = merged.into();
        return;
    }
    spans.push(Span::styled(text.to_string(), style));
}

fn begin_line(
    lines: &[Line<'static>],
    spans: &mut Vec<Span<'static>>,
    cur_w: &mut usize,
    first_prefix: &str,
    cont_prefix: &str,
) {
    let prefix = if lines.is_empty() {
        first_prefix
    } else {
        cont_prefix
    };
    if !prefix.is_empty() {
        spans.push(Span::raw(prefix.to_string()));
        *cur_w += cell_width(prefix);
    }
}

fn finish_line(lines: &mut Vec<Line<'static>>, spans: &mut Vec<Span<'static>>, cur_w: &mut usize) {
    // Trim trailing spaces (old wrapper trims each wrapped line's end).
    while let Some(last) = spans.last_mut() {
        if last.content.trim().is_empty() {
            spans.pop();
            continue;
        }
        let trimmed = last.content.trim_end_matches(' ').to_string();
        if trimmed.len() != last.content.len() {
            last.content = trimmed.into();
        }
        break;
    }
    if spans.iter().all(|s| s.content.is_empty()) {
        lines.push(Line::from(""));
    } else {
        lines.push(Line::from(std::mem::take(spans)));
    }
    *cur_w = 0;
}

/// Wrap styled runs to `width` display cells (old `wrapTextWithAnsi`):
/// word wrapping, trailing spaces trimmed, over-long words split by character,
/// hard newlines preserved, optional first / continuation line prefixes.
pub fn wrap_runs(
    runs: &[StyledText],
    width: usize,
    first_prefix: &str,
    cont_prefix: &str,
) -> Vec<Line<'static>> {
    let width = width.max(1);
    let tokens = tokenize(runs);
    if tokens.is_empty() {
        return vec![Line::from(first_prefix.to_string())];
    }
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut cur_w = 0usize;
    let mut line_started = false;

    for token in tokens {
        if token.hard_break {
            if !line_started {
                begin_line(&lines, &mut spans, &mut cur_w, first_prefix, cont_prefix);
            }
            finish_line(&mut lines, &mut spans, &mut cur_w);
            line_started = false;
            continue;
        }
        if !line_started {
            begin_line(&lines, &mut spans, &mut cur_w, first_prefix, cont_prefix);
            line_started = true;
        }
        let tw = cell_width(&token.text);
        if token.is_space {
            // A whitespace token that overflows is dropped (old wrapper never
            // starts a new line with whitespace).
            if cur_w + tw > width && cur_w > 0 {
                finish_line(&mut lines, &mut spans, &mut cur_w);
                line_started = false;
                continue;
            }
            push_span(&mut spans, &token.text, token.style);
            cur_w += tw;
            continue;
        }
        if tw > width {
            // Over-long word: break character by character.
            if cur_w > 0 && spans.iter().any(|s| !s.content.trim().is_empty()) {
                finish_line(&mut lines, &mut spans, &mut cur_w);
                begin_line(&lines, &mut spans, &mut cur_w, first_prefix, cont_prefix);
                line_started = true;
            }
            let mut chunk = String::new();
            let mut chunk_w = 0usize;
            for ch in token.text.chars() {
                let cw = ch.width().unwrap_or(0);
                if chunk_w + cw > width && !chunk.is_empty() {
                    push_span(&mut spans, &chunk, token.style);
                    chunk.clear();
                    chunk_w = 0;
                    finish_line(&mut lines, &mut spans, &mut cur_w);
                    begin_line(&lines, &mut spans, &mut cur_w, first_prefix, cont_prefix);
                }
                chunk.push(ch);
                chunk_w += cw;
            }
            if !chunk.is_empty() {
                if cur_w + chunk_w > width && cur_w > 0 {
                    finish_line(&mut lines, &mut spans, &mut cur_w);
                    begin_line(&lines, &mut spans, &mut cur_w, first_prefix, cont_prefix);
                }
                push_span(&mut spans, &chunk, token.style);
                cur_w += chunk_w;
            }
            continue;
        }
        if cur_w + tw > width && cur_w > 0 {
            finish_line(&mut lines, &mut spans, &mut cur_w);
            begin_line(&lines, &mut spans, &mut cur_w, first_prefix, cont_prefix);
        }
        push_span(&mut spans, &token.text, token.style);
        cur_w += tw;
    }
    if line_started || lines.is_empty() {
        finish_line(&mut lines, &mut spans, &mut cur_w);
    }
    lines
}

/// Wrap styled runs to `width` with no prefixes.
pub fn wrap_runs_plain(runs: &[StyledText], width: usize) -> Vec<Line<'static>> {
    wrap_runs(runs, width, "", "")
}

/// Wrap plain text to display cells, returning visible strings.
pub fn wrap_strings(text: &str, width: usize) -> Vec<String> {
    let runs = vec![StyledText::new(text.to_string(), Style::default())];
    wrap_runs_plain(&runs, width)
        .into_iter()
        .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
        .collect()
}
