//! Bounded line-diff rendering for turn records (spec 0023a).

use crate::limits::MAX_DIFF_CHARS;
use crate::snapshot::HistoryStore;
use crate::{HistoryError, Result};

const LCS_CELL_BUDGET: usize = 2_000_000;
const TRUNCATED_MARKER: &str = "\n… (diff truncated)\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Same,
    Add,
    Remove,
}

fn line_ops(before: &str, after: &str) -> (Vec<(Op, String)>, usize, usize) {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    let (n, m) = (a.len(), b.len());
    if n.saturating_mul(m) > LCS_CELL_BUDGET {
        let mut ops = Vec::with_capacity(n + m);
        ops.extend(a.iter().map(|line| (Op::Remove, (*line).to_string())));
        ops.extend(b.iter().map(|line| (Op::Add, (*line).to_string())));
        return (ops, n, m);
    }
    let width = m + 1;
    let mut rows = vec![0u32; (n + 1) * width];
    for i in 1..=n {
        for j in 1..=m {
            let same = a[i - 1] == b[j - 1];
            let value = if same {
                rows[(i - 1) * width + (j - 1)] + 1
            } else {
                rows[(i - 1) * width + j].max(rows[i * width + (j - 1)])
            };
            rows[i * width + j] = value;
        }
    }
    let mut ops: Vec<(Op, String)> = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && a[i - 1] == b[j - 1] {
            ops.push((Op::Same, a[i - 1].to_string()));
            i -= 1;
            j -= 1;
        } else if j > 0 && (i == 0 || rows[i * width + (j - 1)] >= rows[(i - 1) * width + j]) {
            ops.push((Op::Add, b[j - 1].to_string()));
            j -= 1;
        } else {
            ops.push((Op::Remove, a[i - 1].to_string()));
            i -= 1;
        }
    }
    ops.reverse();
    (ops, n, m)
}

fn bound_chars(text: String, max_chars: usize) -> String {
    if max_chars == 0 || text.chars().count() <= max_chars {
        return text;
    }
    let marker_len = TRUNCATED_MARKER.chars().count();
    if max_chars <= marker_len {
        return text.chars().take(max_chars).collect();
    }
    let keep = max_chars - marker_len;
    let mut out: String = text.chars().take(keep).collect();
    out.push_str(TRUNCATED_MARKER);
    out
}

/// Render a line diff between two texts without path headers, bounded to
/// `max_chars` characters.
pub fn diff_text(before: &str, after: &str, max_chars: usize) -> String {
    if before == after {
        return String::new();
    }
    let (ops, old_lines, new_lines) = line_ops(before, after);
    let mut out = format!("@@ -1,{old_lines} +1,{new_lines} @@\n");
    for (op, line) in ops {
        let prefix = match op {
            Op::Same => ' ',
            Op::Add => '+',
            Op::Remove => '-',
        };
        out.push(prefix);
        out.push_str(&line);
        out.push('\n');
    }
    bound_chars(out, max_chars)
}

/// Render one file's before/after bytes as a bounded unified-style diff.
/// Non-UTF-8 sides report a binary file line; absent sides show `/dev/null`.
pub fn render_file_diff(
    path: &str,
    before: Option<&[u8]>,
    after: Option<&[u8]>,
    max_chars: usize,
) -> String {
    let before_text = match before {
        None => String::new(),
        Some(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            Err(_) => return bound_chars(format!("Binary file {path} changed\n"), max_chars),
        },
    };
    let after_text = match after {
        None => String::new(),
        Some(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            Err(_) => return bound_chars(format!("Binary file {path} changed\n"), max_chars),
        },
    };
    if before_text == after_text {
        return String::new();
    }
    let header = match (before.is_some(), after.is_some()) {
        (false, true) => format!("--- /dev/null\n+++ b/{path}\n"),
        (true, false) => format!("--- a/{path}\n+++ /dev/null\n"),
        _ => format!("--- a/{path}\n+++ b/{path}\n"),
    };
    let body = diff_text(
        &before_text,
        &after_text,
        max_chars.saturating_sub(header.chars().count()),
    );
    bound_chars(format!("{header}{body}"), max_chars)
}

fn blob_bytes(
    store: &HistoryStore,
    hash: Option<&str>,
    turn: u64,
    path: &str,
) -> Result<Option<Vec<u8>>> {
    let Some(hash) = hash else {
        return Ok(None);
    };
    let blobs = store.blobs();
    if !blobs.has(hash) {
        return Err(HistoryError::MissingSnapshot {
            turn,
            path: path.to_string(),
        });
    }
    Ok(Some(blobs.get(hash)?))
}

/// Render the bounded diff for all files in one recorded turn.
pub fn turn_diff(store: &HistoryStore, turn_seq: u64, max_chars: usize) -> Result<String> {
    let max_chars = if max_chars == 0 {
        MAX_DIFF_CHARS
    } else {
        max_chars
    };
    let record = store
        .turn(turn_seq)?
        .ok_or(HistoryError::MissingTurn { turn: turn_seq })?;
    let mut out = String::new();
    for file in &record.files {
        if out.chars().count() >= max_chars {
            break;
        }
        let before = blob_bytes(store, file.before_hash.as_deref(), turn_seq, &file.path)?;
        let after = blob_bytes(store, file.after_hash.as_deref(), turn_seq, &file.path)?;
        let remaining = max_chars.saturating_sub(out.chars().count());
        let rendered = render_file_diff(&file.path, before.as_deref(), after.as_deref(), remaining);
        out.push_str(&rendered);
    }
    Ok(bound_chars(out, max_chars))
}
