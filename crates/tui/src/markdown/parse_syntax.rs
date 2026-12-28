//! Block-syntax helpers shared by the Markdown block parser.

pub(super) fn starts_block(lines: &[String], i: usize) -> bool {
    let cur = lines[i].trim_end();
    fence_open(cur).is_some()
        || heading(cur).is_some()
        || is_rule(cur)
        || is_blockquote(cur)
        || list_marker(cur).is_some()
        || (is_table_row(cur) && i + 1 < lines.len() && is_table_sep(&lines[i + 1]))
        || indented_code_open(cur).is_some()
}

pub(super) fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

pub(super) fn fence_open(line: &str) -> Option<String> {
    let t = line.trim_start();
    if indent_of(line) > 3 {
        return None;
    }
    for ch in ['`', '~'] {
        let count = t.chars().take_while(|c| *c == ch).count();
        if count >= 3 {
            if ch == '`' && t[count..].contains('`') {
                return None;
            }
            return Some(ch.to_string().repeat(count));
        }
    }
    None
}

pub(super) fn indented_code_open(line: &str) -> Option<usize> {
    if line.trim().is_empty() {
        return None;
    }
    let ind = indent_of(line);
    (ind >= 4).then_some(4)
}

pub(super) fn heading(line: &str) -> Option<(u8, String)> {
    let t = line.trim_start();
    if indent_of(line) > 3 {
        return None;
    }
    let level = t.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = t[level..].strip_prefix(' ')?;
    let text = rest.trim_end().trim_end_matches('#').trim_end().to_string();
    Some((level as u8, text))
}

pub(super) fn setext_level(line: &str) -> Option<u8> {
    let t = line.trim();
    if t.is_empty() {
        return None;
    }
    if t.chars().all(|c| c == '=') && !t.is_empty() && indent_of(line) <= 3 {
        return Some(1);
    }
    if t.chars().all(|c| c == '-') && !t.is_empty() && indent_of(line) <= 3 {
        return Some(2);
    }
    None
}

pub(super) fn is_rule(line: &str) -> bool {
    let t = line.trim();
    if t.len() < 3 || indent_of(line) > 3 {
        return false;
    }
    let first = t.chars().next().unwrap();
    if !matches!(first, '-' | '*' | '_') {
        return false;
    }
    t.chars().all(|c| c == first || c == ' ')
}

pub(super) fn is_blockquote(line: &str) -> bool {
    line.trim_start().starts_with('>')
}

/// A parsed list marker at line start.
#[derive(Debug, Clone, Copy)]
pub(super) struct ListMarker {
    pub(super) ordered: bool,
    pub(super) number: Option<u64>,
    /// Column where the item's content starts.
    pub(super) content_col: usize,
    /// Bytes consumed by the marker (e.g. `"- "` = 2, `"12. "` = 4).
    pub(super) marker_len: usize,
}

pub(super) fn list_marker(line: &str) -> Option<ListMarker> {
    if indent_of(line) > 11 {
        return None;
    }
    let t = line.trim_start();
    let lead = indent_of(line);
    for marker in ["- ", "* ", "+ "] {
        if t.starts_with(marker) {
            return Some(ListMarker {
                ordered: false,
                number: None,
                content_col: lead + marker.len(),
                marker_len: marker.len(),
            });
        }
        if t.trim_end() == &marker[..1] {
            return Some(ListMarker {
                ordered: false,
                number: None,
                content_col: lead + 2,
                marker_len: 1,
            });
        }
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits <= 9 {
        let suffix = &t[digits..];
        for sep in [". ", ") "] {
            if suffix.starts_with(sep) {
                let num = t[..digits].parse::<u64>().ok()?;
                return Some(ListMarker {
                    ordered: true,
                    number: Some(num),
                    content_col: lead + digits + sep.len(),
                    marker_len: digits + sep.len(),
                });
            }
        }
        if let Some(sep) = suffix.chars().next()
            && (sep == '.' || sep == ')')
            && suffix.len() == 1
        {
            let num = t[..digits].parse::<u64>().ok()?;
            return Some(ListMarker {
                ordered: true,
                number: Some(num),
                content_col: lead + digits + 2,
                marker_len: digits + 1,
            });
        }
    }
    None
}

pub(super) fn is_table_row(line: &str) -> bool {
    let t = line.trim();
    t.contains('|') && t.matches('|').count() >= 1
}

pub(super) fn is_table_sep(line: &str) -> bool {
    let cells = table_cells(line);
    !cells.is_empty()
        && cells.iter().all(|c| {
            let c = c.trim();
            let c = c.trim_start_matches(':').trim_end_matches(':');
            !c.is_empty() && c.chars().all(|ch| ch == '-' || ch == ' ')
        })
}

pub(super) fn table_cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let inner = t.strip_prefix('|').unwrap_or(t);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner.split('|').map(|c| c.trim().to_string()).collect()
}
