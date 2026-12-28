//! `Read` paging, fragmentation and status block (spec 0021a).

use super::read_status::{Entry, StatusCtx, digits, error};

pub use crate::limits::{READ_DEFAULT_MAX_CHARS, READ_MAX_CHARS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEndingStyle {
    Lf,
    Crlf,
    Mixed,
}

/// A decoded file's display lines (line endings normalized per style).
#[derive(Debug, Clone)]
pub struct DisplayFile {
    pub lines: Vec<String>,
    pub style: LineEndingStyle,
}

impl DisplayFile {
    pub fn total_lines(&self) -> usize {
        self.lines.len()
    }
}

/// Split decoded text into display lines and classify line endings.
///
/// Pure CRLF files show LF endings (Edit preserves CRLF); mixed/lone CR
/// endings show carriage returns as `\r`.
pub fn display_file(text: &str) -> DisplayFile {
    let bytes = text.as_bytes();
    let (mut has_crlf, mut has_lf, mut has_lone_cr) = (false, false, false);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                has_crlf = true;
                i += 2;
                continue;
            }
            has_lone_cr = true;
        } else if bytes[i] == b'\n' {
            has_lf = true;
        }
        i += 1;
    }
    let style = if has_lone_cr || (has_crlf && has_lf) {
        LineEndingStyle::Mixed
    } else if has_crlf {
        LineEndingStyle::Crlf
    } else {
        LineEndingStyle::Lf
    };
    let mut lines = Vec::new();
    if !text.is_empty() {
        for raw in text.split_inclusive('\n') {
            let content = raw.strip_suffix('\n').unwrap_or(raw);
            let rendered = match style {
                LineEndingStyle::Crlf => content.strip_suffix('\r').unwrap_or(content).to_string(),
                LineEndingStyle::Mixed => content.replace('\r', "\\r"),
                LineEndingStyle::Lf => content.to_string(),
            };
            lines.push(rendered);
        }
    }
    DisplayFile { lines, style }
}

/// Validated Read arguments.
#[derive(Debug, Clone)]
pub struct ReadParams {
    pub path: String,
    pub line_offset: i64,
    pub column_offset: usize,
    pub n_lines: Option<usize>,
    pub requested_max_chars: Option<usize>,
    pub max_chars: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageResult {
    pub output: String,
    pub is_error: bool,
    pub truncated: bool,
}

/// Build the bounded Read page (content + status block) for a display file.
pub fn page(
    file: &DisplayFile,
    params: &ReadParams,
    encoding: Option<&str>,
    lossy: bool,
) -> PageResult {
    let total = file.total_lines();
    let from_tail = params.line_offset < 0;
    let mut entries: Vec<Entry> = Vec::new();
    let (range_start, range_end);
    if !from_tail {
        let start = params.line_offset as usize;
        range_start = start;
        range_end = match params.n_lines {
            Some(m) => start.saturating_add(m.saturating_sub(1)).min(total),
            None => total,
        };
        if start <= total && range_end >= start {
            let max_lines = params.n_lines.unwrap_or(usize::MAX);
            let mut used = 0usize;
            let mut line_no = start;
            while line_no <= range_end && entries.len() < max_lines {
                let raw = &file.lines[line_no - 1];
                let mut remaining = raw.clone();
                if entries.is_empty() && params.column_offset > 0 {
                    let char_len = remaining.chars().count();
                    if params.column_offset > char_len {
                        return error(format!(
                            "column_offset={} is past the end of the starting line {start}. \
                             Read the line from column 0 to inspect its current contents.",
                            params.column_offset
                        ));
                    }
                    remaining = remaining.chars().skip(params.column_offset).collect();
                }
                let line_chars = digits(line_no) + 1 + remaining.chars().count();
                let added = line_chars + usize::from(!entries.is_empty());
                if !entries.is_empty() && used + added > params.max_chars {
                    break;
                }
                used += added;
                entries.push(Entry {
                    line_no,
                    remaining,
                    shown: None,
                });
                line_no += 1;
            }
        }
    } else {
        let k = params.line_offset.unsigned_abs() as usize;
        let total_i = total as i64;
        let rs_i = total_i
            .saturating_add(params.line_offset)
            .saturating_add(1)
            .max(1);
        let re_i = match params.n_lines {
            Some(m) if m < k => rs_i.saturating_add(m as i64 - 1).min(total_i),
            _ => total_i,
        };
        range_start = if rs_i > total_i {
            total.saturating_add(1)
        } else {
            rs_i as usize
        };
        range_end = if re_i < 1 { 0 } else { re_i as usize };
        if range_start <= range_end {
            let mut used = 0usize;
            let mut line_no = range_end;
            loop {
                if line_no < range_start {
                    break;
                }
                let raw = &file.lines[line_no - 1];
                let line_chars = digits(line_no) + 1 + raw.chars().count();
                let added = line_chars + usize::from(!entries.is_empty());
                if !entries.is_empty() && used + added > params.max_chars {
                    break;
                }
                used += added;
                entries.push(Entry {
                    line_no,
                    remaining: raw.clone(),
                    shown: None,
                });
                if line_no == range_start {
                    break;
                }
                line_no -= 1;
            }
            entries.reverse();
        }
    }

    let ctx = StatusCtx {
        params,
        from_tail,
        range_start,
        range_end,
        total_lines: total,
        encoding,
        lossy,
        style: file.style,
    };
    let mut line_incomplete = false;
    loop {
        let built = ctx.assemble(&entries, line_incomplete);
        if built.total_chars <= params.max_chars {
            if built.count == 0 && !built.complete {
                return PageResult {
                    output: format!(
                        "No complete line fits. Continue with the forward Next Read.\n{}",
                        built.status
                    ),
                    is_error: true,
                    truncated: true,
                };
            }
            if built.count == 0 {
                return PageResult {
                    output: built.status,
                    is_error: false,
                    truncated: false,
                };
            }
            return PageResult {
                output: format!("{}\n{}", built.content, built.status),
                is_error: false,
                truncated: !built.complete,
            };
        }
        if entries.len() > 1 {
            if from_tail {
                entries.remove(0);
            } else {
                entries.pop();
            }
            line_incomplete = false;
            continue;
        }
        if entries.len() == 1 && !from_tail {
            let full = entries[0].remaining.chars().count();
            let excess = built.total_chars - params.max_chars;
            let mut k = if line_incomplete {
                entries[0]
                    .shown
                    .unwrap_or(full)
                    .saturating_sub(excess.max(1))
            } else {
                full.saturating_sub(excess)
            };
            if k >= full {
                k = full.saturating_sub(1);
            }
            loop {
                if k == 0 {
                    let kind = if built.status.chars().count() > params.max_chars {
                        "the Read status"
                    } else {
                        "file text and the Read status"
                    };
                    return error(format!(
                        "max_chars={} is too small for {kind}. Increase max_chars.",
                        params.max_chars
                    ));
                }
                entries[0].shown = Some(k);
                line_incomplete = true;
                let candidate = ctx.assemble(&entries, line_incomplete);
                if candidate.total_chars <= params.max_chars {
                    break;
                }
                if k <= 1 {
                    return if candidate.status.chars().count() > params.max_chars {
                        error(format!(
                            "max_chars={} is too small for the Read status. Increase max_chars.",
                            params.max_chars
                        ))
                    } else {
                        error(format!(
                            "max_chars={} is too small for file text and the Read status. \
                             Increase max_chars.",
                            params.max_chars
                        ))
                    };
                }
                k = k.saturating_sub((candidate.total_chars - params.max_chars).max(1));
            }
            continue;
        }
        if entries.len() == 1 && from_tail {
            entries.clear();
            line_incomplete = false;
            continue;
        }
        return error(format!(
            "max_chars={} is too small for the Read status. Increase max_chars.",
            params.max_chars
        ));
    }
}
