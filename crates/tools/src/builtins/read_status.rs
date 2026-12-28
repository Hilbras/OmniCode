//! Status block + `Next Read` rendering for `Read` (spec 0021a), split from
//! `read_page.rs` to keep files small.

use super::read_page::{LineEndingStyle, PageResult, ReadParams};

pub(crate) struct Entry {
    pub line_no: usize,
    pub remaining: String,
    pub shown: Option<usize>,
}

pub(crate) struct Assembled {
    pub content: String,
    pub status: String,
    pub total_chars: usize,
    pub complete: bool,
    pub count: usize,
}

pub(crate) fn digits(n: usize) -> usize {
    n.to_string().len()
}

pub(crate) fn take_chars(text: &str, count: usize) -> String {
    text.chars().take(count).collect()
}

pub(crate) fn error(message: String) -> PageResult {
    PageResult {
        output: message,
        is_error: true,
        truncated: false,
    }
}

fn next_json(
    path: &str,
    line_offset: usize,
    column_offset: Option<usize>,
    n_lines: Option<usize>,
    max_chars: usize,
) -> String {
    let mut out = format!(
        "{{\"path\":{},\"line_offset\":{}",
        serde_json::to_string(path).unwrap_or_else(|_| "\"\"".to_string()),
        line_offset
    );
    if let Some(col) = column_offset {
        out.push_str(&format!(",\"column_offset\":{col}"));
    }
    if let Some(lines) = n_lines {
        out.push_str(&format!(",\"n_lines\":{lines}"));
    }
    out.push_str(&format!(",\"max_chars\":{max_chars}}}"));
    out
}

pub(crate) struct StatusCtx<'a> {
    pub params: &'a ReadParams,
    pub from_tail: bool,
    pub range_start: usize,
    pub range_end: usize,
    pub total_lines: usize,
    pub encoding: Option<&'a str>,
    pub lossy: bool,
    pub style: LineEndingStyle,
}

impl StatusCtx<'_> {
    pub fn assemble(&self, entries: &[Entry], line_incomplete: bool) -> Assembled {
        let count = entries.len();
        let start_line = entries.first().map(|e| e.line_no);
        let end_line = entries.last().map(|e| e.line_no);
        let complete = if self.range_start > self.range_end {
            true
        } else if count == 0 {
            false
        } else {
            start_line == Some(self.range_start)
                && end_line == Some(self.range_end)
                && !line_incomplete
        };
        let mut rendered_lines = Vec::with_capacity(count);
        for entry in entries {
            let content = match entry.shown {
                Some(k) => take_chars(&entry.remaining, k),
                None => entry.remaining.clone(),
            };
            rendered_lines.push(format!("{}\t{}", entry.line_no, content));
        }
        let content = rendered_lines.join("\n");
        let mut parts = Vec::new();
        if count > 0 {
            let word = if count == 1 { "line" } else { "lines" };
            parts.push(format!(
                "{count} {word} read from file starting from line {}.",
                start_line.unwrap_or(1)
            ));
        } else {
            parts.push("No lines read from file.".to_string());
        }
        parts.push(format!("Total lines in file: {}.", self.total_lines));
        if complete {
            parts.push("Requested range complete.".to_string());
        } else {
            parts.push("Character limit reached.".to_string());
        }
        parts.push(format!("Effective max_chars: {}.", self.params.max_chars));
        let eof = !line_incomplete
            && ((count > 0 && end_line == Some(self.total_lines))
                || self.range_start > self.total_lines);
        if eof {
            parts.push("End of file reached.".to_string());
        }
        let first_column = if self.from_tail {
            0
        } else {
            self.params.column_offset
        };
        if count > 0 && !self.from_tail && (first_column > 0 || line_incomplete) {
            let remaining_len = entries[0].remaining.chars().count();
            let shown_len = entries[0].shown.unwrap_or(remaining_len);
            let line_no = entries[0].line_no;
            parts.push(format!(
                "Line {line_no} fragment: columns [{}, {}) of {}. {}",
                first_column,
                first_column + shown_len,
                first_column + remaining_len,
                if line_incomplete {
                    "Line continues."
                } else {
                    "Line complete."
                }
            ));
        }
        if let Some(requested) = self.params.requested_max_chars
            && requested > self.params.max_chars
        {
            parts.push(format!(
                "Requested max_chars={requested} was capped at the configured maximum {}.",
                self.params.max_chars
            ));
        }
        if let Some(next) = self.next_args(entries, count, line_incomplete, first_column) {
            parts.push(format!("Next Read: {next}"));
        }
        if self.style == LineEndingStyle::Mixed {
            parts.push(
                "Mixed or lone carriage-return line endings are shown as \\r. Use exact \\r\\n or \
                 \\r escapes in Edit.old_string for those lines."
                    .to_string(),
            );
        }
        if let Some(encoding) = self.encoding {
            parts.push(format!(
                "Detected file encoding: {encoding}; content transcoded to UTF-8 for display. \
                 Edit and Write expect UTF-8 — convert the file's encoding first (e.g. `iconv` via Bash)."
            ));
        }
        if self.lossy {
            parts.push(
                "Lossy UTF-16 decoding: malformed sequences were replaced with U+FFFD. The decoded \
                 text may differ from the original file."
                    .to_string(),
            );
        }
        let status = format!("<system>{}</system>", parts.join(" "));
        let total_chars = if count > 0 {
            content.chars().count() + 1 + status.chars().count()
        } else {
            status.chars().count()
        };
        Assembled {
            content,
            status,
            total_chars,
            complete,
            count,
        }
    }

    fn next_args(
        &self,
        entries: &[Entry],
        count: usize,
        line_incomplete: bool,
        first_column: usize,
    ) -> Option<String> {
        let complete = if self.range_start > self.range_end {
            true
        } else if count == 0 {
            false
        } else {
            entries[0].line_no == self.range_start
                && entries[count - 1].line_no == self.range_end
                && !line_incomplete
        };
        if complete || (count == 0 && !self.from_tail) {
            return None;
        }
        if self.from_tail {
            let next_start = self.range_start;
            let next_end = if count > 0 {
                entries[0].line_no.saturating_sub(1)
            } else {
                self.range_end
            };
            if next_start > next_end {
                return None;
            }
            return Some(next_json(
                &self.params.path,
                next_start,
                None,
                Some(next_end - next_start + 1),
                self.params.max_chars,
            ));
        }
        if count == 0 {
            return None;
        }
        if line_incomplete {
            let first = &entries[0];
            let col = first_column + first.shown.unwrap_or(0);
            let n = self
                .params
                .n_lines
                .map(|_| self.range_end.saturating_sub(first.line_no) + 1);
            return Some(next_json(
                &self.params.path,
                first.line_no,
                Some(col),
                n,
                self.params.max_chars,
            ));
        }
        let next_start = entries[count - 1].line_no + 1;
        if next_start > self.range_end {
            return None;
        }
        let n = self.params.n_lines.map(|_| self.range_end - next_start + 1);
        Some(next_json(
            &self.params.path,
            next_start,
            None,
            n,
            self.params.max_chars,
        ))
    }
}
