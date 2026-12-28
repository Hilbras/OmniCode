//! Text helpers for page widgets: fuzzy matching, wrapping, rules, muted lines.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::theme::Palette;

/// Fuzzy subsequence match (returns descending cost; lower is better).
pub fn fuzzy_match(query: &str, text: &str) -> Option<i64> {
    let q = query.to_lowercase();
    let t = text.to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    if q.chars().count() > t.chars().count() {
        return None;
    }
    let mut qi = 0usize;
    let mut score = 0i64;
    let mut last = -1i64;
    let mut consecutive = 0i64;
    let qc: Vec<char> = q.chars().collect();
    let tc: Vec<char> = t.chars().collect();
    for (i, ch) in tc.iter().enumerate() {
        if qi >= qc.len() {
            break;
        }
        if *ch == qc[qi] {
            let boundary = i == 0 || matches!(tc[i - 1], ' ' | '-' | '_' | '.' | '/' | ':');
            if last == i as i64 - 1 {
                consecutive += 1;
                score -= consecutive * 5;
            } else {
                consecutive = 0;
                if last >= 0 {
                    score += (i as i64 - last - 1) * 2;
                }
            }
            if boundary {
                score -= 10;
            }
            score += i as i64;
            last = i as i64;
            qi += 1;
        }
    }
    if qi < qc.len() {
        return None;
    }
    if q == t {
        score -= 100;
    }
    Some(score)
}

/// Wrap text into lines of `width` columns (no line cap); overlong single
/// words are clipped with an ellipsis.
pub fn wrap_text_all(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in &words {
        let candidate = if current.is_empty() {
            (*word).to_string()
        } else {
            format!("{current} {word}")
        };
        if candidate.chars().count() <= width {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(current);
        }
        if word.chars().count() <= width {
            current = (*word).to_string();
        } else {
            let clipped: String = word.chars().take(width.saturating_sub(1)).collect();
            current = format!("{clipped}…");
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Wrap text into at most `max_lines` lines of `width` columns (ellipsis on
/// overflow), matching the old TUI's `wrapDescription`.
pub fn wrap_text(text: &str, width: usize, max_lines: usize) -> Vec<String> {
    let width = width.max(1);
    let lines = wrap_text_all(text, width);
    if lines.len() > max_lines {
        let kept: Vec<String> = lines.iter().take(max_lines - 1).cloned().collect();
        let rest = lines[max_lines - 1..].join(" ");
        let clipped: String = rest
            .chars()
            .take(width.saturating_sub(1))
            .collect::<String>()
            .trim_end()
            .to_string();
        let mut out = kept;
        out.push(format!("{clipped}…"));
        return out;
    }
    lines
}

/// Full-width primary rule.
pub fn rule(width: usize, palette: &Palette) -> Line<'static> {
    Line::from(Span::styled(
        "─".repeat(width.max(1)),
        palette.fg(palette.primary),
    ))
}

/// Page header lines: rule, ` Title`, hint, blank.
pub fn page_header(title: &str, hint: &str, palette: &Palette) -> Vec<Line<'static>> {
    vec![
        rule(60, palette),
        Line::from(Span::styled(
            format!(" {title}"),
            palette.bold(palette.primary),
        )),
        Line::from(Span::styled(
            format!(" {hint}"),
            palette.fg(palette.text_dim),
        )),
        Line::from(""),
    ]
}

/// Helpers for muted/dim lines.
pub fn muted(text: impl Into<String>, palette: &Palette) -> Line<'static> {
    Line::from(Span::styled(
        text.into(),
        Style::default().fg(palette.text_muted),
    ))
}

pub fn dim(text: impl Into<String>, palette: &Palette) -> Line<'static> {
    Line::from(Span::styled(
        text.into(),
        Style::default().fg(palette.text_dim),
    ))
}

pub fn strong(text: impl Into<String>, palette: &Palette) -> Line<'static> {
    Line::from(Span::styled(text.into(), palette.bold(palette.text_strong)))
}
