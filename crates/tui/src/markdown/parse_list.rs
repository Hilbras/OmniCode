//! List block parsing (grouped, nested, loose/tight items).
//!
//! Mirrors marked's list grouping: sibling markers at the same content column
//! join one list, nested markers (indented under an item) become a child
//! `List` block inside that item, blank lines make the list loose (one blank
//! line between items), and unindented lazy lines continue the item's first
//! paragraph.

use super::parse::{List, ListItem, Parser};
use super::parse_syntax::indent_of;
use super::parse_syntax::{ListMarker, list_marker, starts_block};

impl Parser {
    pub(super) fn list_block(&mut self, start: usize) -> (List, usize) {
        let first = list_marker(&self.lines[start]).expect("caller checked list marker");
        let base_col = first.content_col;
        let base_indent = indent_of(&self.lines[start]);
        let mut list = List {
            ordered: first.ordered,
            start: first.number.unwrap_or(1),
            loose: false,
            items: Vec::new(),
        };
        let mut i = start;
        while let Some(marker) = list_marker(&self.lines[i]) {
            // A sibling item: same list kind, same leading indent (marker
            // widths may differ, e.g. `2. two` then `10. ten`).
            if marker.ordered != list.ordered || indent_of(&self.lines[i]) != base_indent {
                break;
            }
            let (item, next) = self.list_item(i, marker, base_col);
            list.items.push(item);
            i = next;
            if i >= self.lines.len() {
                break;
            }
            // A blank line between sibling items makes the list loose; a
            // trailing blank before outer content is left for the outer
            // parser (old marked emitted a `space` token after the list).
            if self.lines[i].trim().is_empty() {
                let mut j = i;
                while j < self.lines.len() && self.lines[j].trim().is_empty() {
                    j += 1;
                }
                if j >= self.lines.len() {
                    // Leave the blank run for the outer parser (old `space`).
                    break;
                }
                let sibling = list_marker(&self.lines[j]).is_some_and(|m| {
                    m.ordered == list.ordered && indent_of(&self.lines[j]) == base_indent
                });
                if sibling {
                    list.loose = true;
                    i = j;
                    continue;
                }
                break;
            }
        }
        (list, i)
    }

    /// Parse one item starting at `start`. Returns the item and the next line
    /// index (which points at a blank run when the item ended at one).
    fn list_item(
        &mut self,
        start: usize,
        marker: ListMarker,
        base_col: usize,
    ) -> (ListItem, usize) {
        let line = self.lines[start].clone();
        let first = line.trim_start();
        let rest = &first[marker.marker_len.min(first.len())..];
        let mut task = None;
        let mut rest = rest.to_string();
        if let Some((checked, remainder)) = task_marker(&rest) {
            task = Some(checked);
            rest = remainder.to_string();
        }
        let mut body: Vec<String> = vec![rest];
        let content_col = marker.content_col;
        let mut i = start + 1;
        while i < self.lines.len() {
            let cur = self.lines[i].clone();
            let trimmed = cur.trim_end();
            if trimmed.trim().is_empty() {
                // Gather the run of blanks, then decide.
                let mut j = i;
                while j < self.lines.len() && self.lines[j].trim().is_empty() {
                    j += 1;
                }
                if j >= self.lines.len() {
                    // Leave `i` at the trailing blank run so the outer parser
                    // still renders it as a `Space` token (old marked).
                    break;
                }
                let ind = indent_of(&self.lines[j]);
                if ind >= content_col {
                    // Blank + indented content continues the item.
                    body.push(String::new());
                    i += 1;
                    continue;
                }
                // Blank + sibling/outer content ends the item; keep `i` at
                // the blank run so the list/outer parser sees it.
                break;
            }
            let ind = indent_of(trimmed);
            if ind >= content_col {
                let cut = content_col.min(trimmed.len());
                body.push(trimmed[cut..].to_string());
                i += 1;
                continue;
            }
            if list_marker(trimmed).is_some() || starts_block(&self.lines, i) {
                break;
            }
            // Lazy continuation of the first paragraph (unindented line).
            let last_is_blank = body.last().is_some_and(|l| l.is_empty());
            if !last_is_blank && !body.is_empty() {
                body.push(trimmed.trim_start().to_string());
                i += 1;
                continue;
            }
            break;
        }
        while body.last().is_some_and(|l| l.is_empty()) {
            body.pop();
        }
        let mut sub = Parser { lines: body };
        let blocks = sub.blocks(0);
        let _ = base_col;
        (ListItem { task, blocks }, i)
    }
}

fn task_marker(rest: &str) -> Option<(bool, &str)> {
    let t = rest.trim_start();
    let check = t.strip_prefix('[')?;
    let mut chars = check.chars();
    let flag = chars.next()?;
    if chars.next()? != ']' {
        return None;
    }
    let after = chars.as_str();
    let rest = match after.strip_prefix(' ') {
        Some(r) => r,
        None if after.is_empty() => after,
        None => return None,
    };
    let checked = match flag {
        ' ' => false,
        'x' | 'X' => true,
        _ => return None,
    };
    Some((checked, rest))
}
