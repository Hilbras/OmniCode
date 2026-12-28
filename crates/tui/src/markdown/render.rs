//! Render parsed Markdown blocks and chat messages into ratatui lines.
//!
//! Formatting follows the old OmniCode TUI's `Markdown` component and app
//! theme: block spacing mirrors the old token-adjacency rules (`space` tokens
//! for blank runs, auto blank lines after headings/code/quotes/tables/rules,
//! none between paragraphs and lists or between tight list items), bullets
//! become `• ` with 4-space nesting, ordered lists renumber from their start,
//! headings drop their `#` prefixes, code fences use two-space indented
//! highlighted lines, tables are box-drawn with wrapped cells, blockquotes are
//! dim italic `│ ` blocks, and messages use `● ` / `❯ ` bullets.

use ratatui::style::Style;
use ratatui::text::Line;

use crate::markdown::parse::{Block, parse_blocks};
use crate::markdown::style_text::cell_width;
use crate::theme::Palette;

/// Outer transcript gutter (old `CHROME_GUTTER = 1`).
pub const GUTTER: &str = " ";
/// Message-body indent used after the bullet (old `MESSAGE_INDENT = '  '`).
pub const MESSAGE_INDENT: &str = "  ";

/// Approximate terminal cells for a string (unicode-width: CJK/emoji are 2).
pub fn display_width(text: &str) -> usize {
    cell_width(text)
}

/// Wrap plain text to `width` display cells, preserving explicit newlines.
pub fn wrap_plain(text: &str, width: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    crate::markdown::style_text::wrap_strings(text, width.max(1))
}

/// Render Markdown into lines without an outer message bullet.
pub fn render_markdown(text: &str, width: usize, palette: &Palette) -> Vec<Line<'static>> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let width = width.max(4);
    let blocks = parse_blocks(text);
    render_blocks(&blocks, width, palette, base_style(palette), false)
}

/// Default body text style (assistant Markdown text colour).
pub(super) fn base_style(palette: &Palette) -> Style {
    Style::default().fg(palette.text)
}

/// Kind of a block for old token-adjacency spacing decisions.
fn next_blank_rule(block: &Block, next: Option<&Block>, in_item: bool) -> bool {
    if in_item || next.is_none() {
        return false;
    }
    let next_is_space = matches!(next, Some(Block::Space));
    if next_is_space {
        return false;
    }
    match block {
        Block::Heading { .. }
        | Block::Code { .. }
        | Block::Quote(_)
        | Block::Rule
        | Block::Table { .. } => true,
        Block::Paragraph(_) => !matches!(next, Some(Block::List(_))),
        Block::List(_) | Block::Space => false,
    }
}

/// Render a block sequence at `width` with old spacing rules. When `in_item`
/// is true (list item bodies) no automatic trailing blanks are added: blank
/// lines come only from explicit `Space` blocks.
pub(super) fn render_blocks(
    blocks: &[Block],
    width: usize,
    palette: &Palette,
    base: Style,
    in_item: bool,
) -> Vec<Line<'static>> {
    let mut out: Vec<Line<'static>> = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        match block {
            Block::Space => {
                out.push(Line::from(""));
                continue;
            }
            Block::List(list) => {
                out.extend(crate::markdown::render_list::render_list(
                    list, 0, width, palette, base,
                ));
                continue;
            }
            other => {
                out.extend(render_block_inner(other, width, palette, base));
                if next_blank_rule(other, blocks.get(i + 1), in_item) {
                    out.push(Line::from(""));
                }
            }
        }
    }
    out
}

/// Render one non-list, non-space block at `width`.
pub(super) fn render_block_inner(
    block: &Block,
    width: usize,
    palette: &Palette,
    base: Style,
) -> Vec<Line<'static>> {
    crate::markdown::render_blocks::render_block(block, width, palette, base)
}

/// Add a modifier (bold/italic/underline) to a style.
pub(super) fn with_modifier(style: Style, modifier: ratatui::style::Modifier) -> Style {
    let mut out = style;
    out.add_modifier |= modifier;
    out
}
