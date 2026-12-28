//! List rendering matching the old `renderList`: `• ` bullets, ordered
//! renumbering from the list's start, 4-space per-depth nesting, continuation
//! prefix aligned to the marker width, loose lists separated by a blank line,
//! nested blocks (code, quotes, tables) inside item bodies.

use ratatui::style::Style;
use ratatui::text::Line;

use crate::markdown::parse::{Block, List};
use crate::markdown::render::render_blocks;
use crate::markdown::style_text::cell_width;

pub(super) fn render_list(
    list: &List,
    depth: usize,
    width: usize,
    palette: &crate::theme::Palette,
    base: Style,
) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let indent = "    ".repeat(depth);
    for (i, item) in list.items.iter().enumerate() {
        let is_last = i == list.items.len() - 1;
        let bullet = if list.ordered {
            format!("{}. ", list.start + i as u64)
        } else {
            "- ".to_string()
        };
        let task = match item.task {
            Some(true) => "[x] ",
            Some(false) => "[ ] ",
            None => "",
        };
        let marker = format!("{bullet}{task}");
        // App theme: leading `-` becomes `• `; ordered stays `N. `.
        let displayed = if list.ordered {
            marker.clone()
        } else {
            format!("• {}", &marker[2..])
        };
        let first_prefix = format!("{indent}{displayed}");
        let cont_prefix = format!("{indent}{}", " ".repeat(cell_width(&marker)));
        let first_w = cell_width(&first_prefix);
        let item_width = width.saturating_sub(first_w).max(1);
        let mut rendered_any = false;
        render_item_blocks(
            &item.blocks,
            depth,
            &first_prefix,
            &cont_prefix,
            item_width,
            width,
            palette,
            base,
            &mut lines,
            &mut rendered_any,
        );
        if !rendered_any {
            lines.push(Line::from(first_prefix.clone()));
        }
        if list.loose && !is_last {
            lines.push(Line::from(""));
        }
    }
    lines
}

/// Render an item's blocks with the first block's lines prefixed by the
/// marker (or continuation prefix) and nested lists pushed at depth+1.
#[allow(clippy::too_many_arguments)]
fn render_item_blocks(
    blocks: &[Block],
    depth: usize,
    first_prefix: &str,
    cont_prefix: &str,
    item_width: usize,
    width: usize,
    palette: &crate::theme::Palette,
    base: Style,
    lines: &mut Vec<Line<'static>>,
    rendered_any: &mut bool,
) {
    // Old renderList called `renderToken(itemToken, itemWidth, undefined)`
    // with no next-token type, so every block inside an item produces its own
    // trailing blank line (unless it is a nested list, which doesn't).
    let _ = width;
    for block in blocks {
        if let Block::List(child) = block {
            let nested =
                crate::markdown::render_list::render_list(child, depth + 1, width, palette, base);
            lines.extend(nested);
            *rendered_any = true;
            continue;
        }
        let block_lines = crate::markdown::render::render_blocks(
            std::slice::from_ref(block),
            item_width,
            palette,
            base,
            false,
        );
        for line in block_lines {
            let prefix = if *rendered_any {
                cont_prefix
            } else {
                first_prefix
            };
            let mut spans = vec![ratatui::text::Span::raw(prefix.to_string())];
            spans.extend(line.spans);
            lines.push(Line::from(spans));
            *rendered_any = true;
        }
    }
    let _ = render_blocks;
}
