//! Search text extraction: which durable events are indexed, bounded text,
//! query terms, snippets and time-bound parsing.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::limits::{
    SEARCH_MAX_TOOL_OUTPUT_CHARS, SEARCH_SNIPPET_CHARS, SEARCH_SNIPPET_CLOSE, SEARCH_SNIPPET_OPEN,
};

/// What a search hit represents (exposed as the `kind` filter).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    User,
    Assistant,
    Tool,
}

impl SearchKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SearchKind::User => "user",
            SearchKind::Assistant => "assistant",
            SearchKind::Tool => "tool",
        }
    }

    /// Parse a user-supplied kind (aliases accept event-kind spellings).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "user" | "prompt" | "prompt_submitted" | "steer_delivered" => Some(SearchKind::User),
            "assistant" | "assistant_message" | "reply" => Some(SearchKind::Assistant),
            "tool" | "tool_result" | "tool_output" | "output" => Some(SearchKind::Tool),
            _ => None,
        }
    }
}

/// One extracted searchable document derived from an event payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchDoc {
    pub kind: String,
    pub role: SearchKind,
    pub text: String,
}

/// Extract the indexed text of a durable event.
///
/// Indexed: user prompts (`prompt_submitted`, `steer_delivered`), assistant
/// message text (`assistant_message`) and bounded tool outputs
/// (`tool_result`). Other events are not searchable.
pub fn extract_search_doc(kind: &str, payload: &Value) -> Option<SearchDoc> {
    let (role, text) = match kind {
        "prompt_submitted" | "steer_delivered" => (
            SearchKind::User,
            payload.get("text").and_then(Value::as_str)?.to_string(),
        ),
        "assistant_message" => (
            SearchKind::Assistant,
            payload.get("text").and_then(Value::as_str)?.to_string(),
        ),
        "tool_result" => {
            let output = payload
                .get("output")
                .or_else(|| payload.get("content"))
                .and_then(Value::as_str)?;
            (
                SearchKind::Tool,
                bound_chars(output, SEARCH_MAX_TOOL_OUTPUT_CHARS),
            )
        }
        _ => return None,
    };
    if text.trim().is_empty() {
        return None;
    }
    Some(SearchDoc {
        kind: kind.to_string(),
        role,
        text,
    })
}

/// First `max` characters of `text` (char-boundary safe).
pub fn bound_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

/// Collapse whitespace runs to single spaces and trim.
pub fn collapse_ws(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(4096));
    let mut space = false;
    for ch in text.chars() {
        if ch.is_whitespace() || ch.is_control() {
            if !out.is_empty() {
                space = true;
            }
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(ch);
        }
    }
    out
}

/// Whitespace-separated query terms (lowercased, empty terms dropped).
pub fn terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .filter(|t| !t.is_empty())
        .map(|t| t.to_lowercase())
        .collect()
}

/// Whether every query term occurs in `text` (case-insensitive substring).
pub fn text_matches_query(text: &str, query: &str) -> bool {
    let lower = text.to_lowercase();
    let terms = terms(query);
    !terms.is_empty() && terms.iter().all(|term| lower.contains(term))
}

/// Build an FTS5 match expression: quoted terms joined with AND.
pub fn fts_query(query: &str) -> String {
    let parts: Vec<String> = query
        .split_whitespace()
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
        .collect();
    if parts.is_empty() {
        "\"\"".to_string()
    } else {
        parts.join(" ")
    }
}

fn find_char_window(text_chars: &[char], term: &str) -> Option<(usize, usize)> {
    let term_chars: Vec<char> = term.chars().collect();
    if term_chars.is_empty() || text_chars.len() < term_chars.len() {
        return None;
    }
    let lower_text: Vec<char> = text_chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let lower_term: Vec<char> = term_chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    lower_text
        .windows(lower_term.len())
        .position(|w| w == lower_term.as_slice())
        .map(|start| (start, start + lower_term.len()))
}

/// Build a bounded snippet around the first matching term, marking matches
/// with `[[...]]` and eliding with `…`. Used by the LIKE fallback, live-tail
/// hits and surrounding-message previews.
pub fn snippet_from_text(text: &str, query: &str) -> String {
    let collapsed = collapse_ws(text);
    if collapsed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = collapsed.chars().collect();
    let hit = terms(query)
        .iter()
        .filter_map(|term| find_char_window(&chars, term))
        .min_by_key(|(start, _)| *start);
    let Some((start, end)) = hit else {
        return take_with_ellipsis(&chars, SEARCH_SNIPPET_CHARS);
    };
    let context = SEARCH_SNIPPET_CHARS / 2;
    let window_start = start.saturating_sub(context);
    let window_end = (end + context).min(chars.len());
    let mut out = String::new();
    if window_start > 0 {
        out.push('…');
    }
    out.extend(chars[window_start..start].iter());
    out.push_str(SEARCH_SNIPPET_OPEN);
    out.extend(chars[start..end].iter());
    out.push_str(SEARCH_SNIPPET_CLOSE);
    out.extend(chars[end..window_end].iter());
    if window_end < chars.len() {
        out.push('…');
    }
    out
}

fn take_with_ellipsis(chars: &[char], max: usize) -> String {
    let mut out: String = chars.iter().take(max).collect();
    if chars.len() > max {
        out.push('…');
    }
    out
}

/// Parse a time bound: unix seconds/milliseconds or an ISO-8601 UTC date/time
/// (`YYYY-MM-DD`, `YYYY-MM-DDTHH:MM[:SS]Z`).
pub fn parse_time_bound(raw: &str) -> Option<i64> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(number) = text.parse::<i64>() {
        return Some(if number.abs() >= 100_000_000_000 {
            number
        } else {
            number.saturating_mul(1000)
        });
    }
    let (date, time) = match text.split_once('T').or_else(|| text.split_once(' ')) {
        Some((date, time)) => (date, Some(time)),
        None => (text, None),
    };
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: i64 = date_parts.next()?.parse().ok()?;
    let day: i64 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() || !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let month_days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day > month_days[(month - 1) as usize] {
        return None;
    }
    let mut millis = days_from_civil(year, month, day) * 86_400_000;
    if let Some(time) = time {
        let time = time
            .strip_suffix('Z')
            .or_else(|| time.strip_suffix('z'))
            .unwrap_or(time);
        let mut time_parts = time.split(':');
        let hour: i64 = time_parts.next()?.parse().ok()?;
        let minute: i64 = time_parts
            .next()
            .map(str::parse)
            .transpose()
            .ok()?
            .unwrap_or(0);
        let second: i64 = time_parts
            .next()
            .map(str::parse)
            .transpose()
            .ok()?
            .unwrap_or(0);
        if time_parts.next().is_some() || hour > 23 || minute > 59 || second > 60 {
            return None;
        }
        millis += hour * 3_600_000 + minute * 60_000 + second * 1000;
    }
    Some(millis)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Hinnant).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extraction_indexes_only_durable_text_events() {
        let prompt = extract_search_doc("prompt_submitted", &json!({"text":"fix parser"})).unwrap();
        assert_eq!(prompt.role, SearchKind::User);
        assert_eq!(prompt.text, "fix parser");
        let assistant = extract_search_doc(
            "assistant_message",
            &json!({"text":"fixed it", "thinking":"secret"}),
        )
        .unwrap();
        assert_eq!(assistant.role, SearchKind::Assistant);
        assert_eq!(assistant.text, "fixed it");
        let tool = extract_search_doc("tool_result", &json!({"output":"needle out"})).unwrap();
        assert_eq!(tool.role, SearchKind::Tool);
        assert!(extract_search_doc("note", &json!({"text":"needle"})).is_none());
        assert!(extract_search_doc("prompt_submitted", &json!({"text":"  "})).is_none());
    }

    #[test]
    fn tool_output_is_bounded() {
        let long = "a".repeat(SEARCH_MAX_TOOL_OUTPUT_CHARS + 50);
        let doc = extract_search_doc("tool_result", &json!({"output": long})).unwrap();
        assert_eq!(doc.text.chars().count(), SEARCH_MAX_TOOL_OUTPUT_CHARS);
    }

    #[test]
    fn snippet_marks_first_term_and_elides() {
        let text = format!(
            "{} needle parser failure {}",
            "x".repeat(300),
            "y".repeat(300)
        );
        let snip = snippet_from_text(&text, "NEEDLE parser");
        assert!(snip.contains("[[needle]]"), "{snip}");
        assert!(snip.starts_with('…') && snip.ends_with('…'), "{snip}");
        assert!(snip.chars().count() < 300);
    }

    #[test]
    fn time_bounds_parse_seconds_millis_and_iso() {
        assert_eq!(parse_time_bound("1700000000"), Some(1_700_000_000_000));
        assert_eq!(parse_time_bound("1700000000000"), Some(1_700_000_000_000));
        assert_eq!(
            parse_time_bound("2023-11-14T22:13:20Z"),
            Some(1_700_000_000_000)
        );
        assert_eq!(parse_time_bound("2023-11-14"), Some(1_699_920_000_000));
        assert_eq!(parse_time_bound("not a date"), None);
        assert_eq!(parse_time_bound("2023-13-01"), None);
    }

    #[test]
    fn terms_and_matching_are_case_insensitive() {
        assert!(text_matches_query("Fix The Parser", "parser fix"));
        assert!(!text_matches_query("Fix The Parser", "compiler"));
        assert_eq!(collapse_ws(" a \n b\t c "), "a b c");
        assert_eq!(fts_query("say \"hi\""), "\"say\" \"\"\"hi\"\"\"");
    }
}
