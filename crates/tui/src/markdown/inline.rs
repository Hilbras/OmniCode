//! Inline markdown parser producing a nested tree (old marked inline tokens:
//! strong/em/code/link/strike can nest inside each other).

use crate::markdown::inline_links::{
    is_email_local, parse_angle_autolink, parse_bare_url, parse_email,
};
use crate::markdown::inline_scanners::{parse_code_span, parse_link};

/// Inline token; styles nest via child lists.
#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    Text(String),
    Strong(Vec<Inline>),
    Em(Vec<Inline>),
    Code(String),
    Strike(Vec<Inline>),
    Link {
        children: Vec<Inline>,
        url: String,
    },
    /// A soft line break inside a paragraph (old marked newline in text).
    Break,
}

/// Parse an inline string into styled chunks. Unmatched markers stay literal.
pub fn parse_inline(input: &str) -> Vec<Inline> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    parse_chars(&chars, &mut out);
    coalesce(out)
}

fn parse_chars(chars: &[char], out: &mut Vec<Inline>) {
    let mut i = 0usize;
    let mut text = String::new();
    let flush = |out: &mut Vec<Inline>, text: &mut String| {
        if !text.is_empty() {
            out.push(Inline::Text(std::mem::take(text)));
        }
    };
    let push =
        |out: &mut Vec<Inline>, text: &mut String, node: Inline, next: usize, i: &mut usize| {
            flush(out, text);
            out.push(node);
            *i = next;
        };
    while i < chars.len() {
        let c = chars[i];
        // Backslash escape: punctuation is normalized (old default).
        if c == '\\' && i + 1 < chars.len() && is_escapable(chars[i + 1]) {
            text.push(chars[i + 1]);
            i += 2;
            continue;
        }
        // Inline code: `code` or `` `code` `` (matching run length).
        if c == '`'
            && let Some((code, next)) = parse_code_span(chars, i)
        {
            push(out, &mut text, Inline::Code(code), next, &mut i);
            continue;
        }
        // Image: ![alt](url) renders as its plain alt text.
        if c == '!'
            && chars.get(i + 1) == Some(&'[')
            && let Some((label, _url, next)) = parse_link(chars, i + 1)
        {
            push(
                out,
                &mut text,
                Inline::Text(label.iter().collect()),
                next,
                &mut i,
            );
            continue;
        }
        // Link: [text](url).
        if c == '['
            && let Some((label, url, next)) = parse_link(chars, i)
        {
            let mut children = Vec::new();
            parse_chars(&label, &mut children);
            push(
                out,
                &mut text,
                Inline::Link {
                    children: coalesce(children),
                    url,
                },
                next,
                &mut i,
            );
            continue;
        }
        // Angle autolink or inline HTML: <https://…>, <mailto:…>, <a@b>.
        if c == '<'
            && let Some((display, url, next)) = parse_angle_autolink(chars, i)
        {
            push(
                out,
                &mut text,
                Inline::Link {
                    children: vec![Inline::Text(display)],
                    url,
                },
                next,
                &mut i,
            );
            continue;
        }
        // Bare URL autolink (http/https/www) when at a word boundary.
        if (c == 'h' || c == 'w')
            && (i == 0 || !chars[i - 1].is_alphanumeric())
            && let Some((url, display, next)) = parse_bare_url(chars, i)
        {
            push(
                out,
                &mut text,
                Inline::Link {
                    children: vec![Inline::Text(display)],
                    url,
                },
                next,
                &mut i,
            );
            continue;
        }
        // Bare email autolink (GFM) when at a word boundary.
        if c.is_ascii_alphanumeric()
            && (i == 0 || !is_email_local(chars[i - 1]))
            && let Some((display, next)) = parse_email(chars, i)
        {
            push(
                out,
                &mut text,
                Inline::Link {
                    children: vec![Inline::Text(display.clone())],
                    url: format!("mailto:{display}"),
                },
                next,
                &mut i,
            );
            continue;
        }
        // Strikethrough: ~~text~~ (strict: no spaces at the edges).
        if c == '~'
            && i + 1 < chars.len()
            && chars[i + 1] == '~'
            && i + 2 < chars.len()
            && !chars[i + 2].is_whitespace()
            && let Some(end) = find_seq(chars, i + 2, &['~', '~'])
            && end > i + 2
            && !chars[end - 1].is_whitespace()
        {
            let mut inner = Vec::new();
            parse_chars(&chars[i + 2..end], &mut inner);
            push(
                out,
                &mut text,
                Inline::Strike(coalesce(inner)),
                end + 2,
                &mut i,
            );
            continue;
        }
        // Bold+italic ***text***.
        if c == '*'
            && i + 2 < chars.len()
            && chars[i + 1] == '*'
            && chars[i + 2] == '*'
            && let Some(end) = find_seq(chars, i + 3, &['*', '*', '*'])
            && end > i + 3
        {
            let mut inner = Vec::new();
            parse_chars(&chars[i + 3..end], &mut inner);
            push(
                out,
                &mut text,
                Inline::Strong(vec![Inline::Em(coalesce(inner))]),
                end + 3,
                &mut i,
            );
            continue;
        }
        // Strong: **text** or __text__ (GFM: `_` delimiters cannot be
        // intraword, so `snake__x__y` stays literal).
        if (c == '*' || c == '_')
            && i + 1 < chars.len()
            && chars[i + 1] == c
            && strong_boundary_ok(chars, i, c)
            && let Some(end) = find_seq(chars, i + 2, &[c, c])
            && end > i + 2
            && (c != '_' || !chars.get(end + 2).is_some_and(|n| n.is_alphanumeric()))
        {
            let mut inner = Vec::new();
            parse_chars(&chars[i + 2..end], &mut inner);
            push(
                out,
                &mut text,
                Inline::Strong(coalesce(inner)),
                end + 2,
                &mut i,
            );
            continue;
        }
        // Emphasis: *text* or _text_ (no space inside; _ not inside a word).
        if (c == '*' || c == '_')
            && i + 1 < chars.len()
            && !chars[i + 1].is_whitespace()
            && em_boundary_ok(chars, i, c)
            && let Some(end) = find_em_close(chars, i + 1, c)
            && end > i + 1
        {
            let mut inner = Vec::new();
            parse_chars(&chars[i + 1..end], &mut inner);
            push(out, &mut text, Inline::Em(coalesce(inner)), end + 1, &mut i);
            continue;
        }
        if c == '\n' {
            flush(out, &mut text);
            out.push(Inline::Break);
            i += 1;
            continue;
        }
        text.push(c);
        i += 1;
    }
    flush(out, &mut text);
}

fn is_escapable(c: char) -> bool {
    matches!(
        c,
        '\\' | '`'
            | '*'
            | '_'
            | '{'
            | '}'
            | '['
            | ']'
            | '('
            | ')'
            | '#'
            | '+'
            | '-'
            | '.'
            | '!'
            | '~'
            | '|'
            | '>'
            | '<'
    )
}

fn strong_boundary_ok(chars: &[char], i: usize, c: char) -> bool {
    if c == '_' && i > 0 && chars[i - 1].is_alphanumeric() {
        return false;
    }
    chars.get(i + 2).is_some_and(|next| !next.is_whitespace())
}

fn em_boundary_ok(chars: &[char], i: usize, c: char) -> bool {
    if c == '_' && i > 0 && chars[i - 1].is_alphanumeric() {
        return false;
    }
    !chars.get(i + 1).is_some_and(|next| *next == c)
}

fn find_em_close(chars: &[char], start: usize, c: char) -> Option<usize> {
    let mut i = start;
    while i < chars.len() {
        if chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i] == '\n' {
            return None;
        }
        if chars[i] == c {
            // A nested strong `**…**` (or `__…__`) is skipped as a unit so
            // `*a **b** c*` closes at the final `*`.
            if chars.get(i + 1) == Some(&c) {
                if i > start
                    && !chars[i - 1].is_whitespace()
                    && let Some(end) = find_seq(chars, i + 2, &[c, c])
                    && end > i + 2
                {
                    i = end + 2;
                    continue;
                }
                i += 2;
                continue;
            }
            if i > start && !chars[i - 1].is_whitespace() {
                if c == '_' && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric()) {
                    i += 1;
                    continue;
                }
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn find_seq(chars: &[char], start: usize, needle: &[char]) -> Option<usize> {
    let mut i = start;
    while i + needle.len() <= chars.len() {
        if chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i..i + needle.len()] == *needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Merge adjacent text nodes so styling/width passes see longer runs.
fn coalesce(nodes: Vec<Inline>) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    for node in nodes {
        match node {
            Inline::Text(t) => {
                if let Some(Inline::Text(prev)) = out.last_mut() {
                    prev.push_str(&t);
                } else {
                    out.push(Inline::Text(t));
                }
            }
            other => out.push(other),
        }
    }
    out
}
