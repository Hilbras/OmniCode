//! Inline autolink scanners: angle autolinks, bare URLs and GFM emails.

pub(super) fn parse_angle_autolink(
    chars: &[char],
    start: usize,
) -> Option<(String, String, usize)> {
    let mut end = start + 1;
    while end < chars.len() && chars[end] != '>' && !chars[end].is_whitespace() {
        end += 1;
    }
    if end >= chars.len() || chars[end] != '>' || end == start + 1 {
        return None;
    }
    let inner: String = chars[start + 1..end].iter().collect();
    if inner.starts_with("http://") || inner.starts_with("https://") {
        return Some((inner.clone(), inner, end + 1));
    }
    if let Some(rest) = inner.strip_prefix("mailto:") {
        return Some((rest.to_string(), inner, end + 1));
    }
    if is_email(&inner) {
        return Some((inner.clone(), format!("mailto:{inner}"), end + 1));
    }
    None
}

/// Bare GFM-style URL: `https?://…` or `www.…`, with trailing punctuation
/// trimmed and balanced parens kept (old `CjkBoundaryUrlTokenizer`).
pub(super) fn parse_bare_url(chars: &[char], start: usize) -> Option<(String, String, usize)> {
    let rest: String = chars[start..].iter().take(12).collect();
    let scheme_len = if rest.starts_with("https://") {
        8
    } else if rest.starts_with("http://") {
        7
    } else if rest.starts_with("www.") {
        4
    } else {
        return None;
    };
    let mut end = start;
    while end < chars.len() {
        let ch = chars[end];
        if ch.is_whitespace() || is_cjk_url_stop(ch) {
            break;
        }
        end += 1;
    }
    if end <= start + scheme_len {
        return None;
    }
    while let Some(last) = chars.get(end - 1).copied() {
        if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'') {
            end -= 1;
        } else if last == ')' {
            let opens = chars[start..end].iter().filter(|c| **c == '(').count();
            let closes = chars[start..end].iter().filter(|c| **c == ')').count();
            if closes > opens {
                end -= 1;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    if end <= start + scheme_len {
        return None;
    }
    let display: String = chars[start..end].iter().collect();
    let url = if display.starts_with("www.") {
        format!("http://{display}")
    } else {
        display.clone()
    };
    Some((url, display, end))
}

pub(super) fn parse_email(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut i = start;
    while i < chars.len() && is_email_local(chars[i]) {
        i += 1;
    }
    if i >= chars.len() || chars[i] != '@' || i == start {
        return None;
    }
    let at = i;
    i += 1;
    let domain_start = i;
    while i < chars.len() && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '.' | '-')) {
        i += 1;
    }
    if i == domain_start || chars[domain_start] == '.' || chars[i - 1] == '.' {
        return None;
    }
    let email: String = chars[start..i].iter().collect();
    if !is_email(&email)
        || chars
            .get(i)
            .is_some_and(|c| c.is_alphanumeric() || *c == '_')
    {
        return None;
    }
    let _ = at;
    Some((email, i))
}

pub(super) fn is_email_local(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-')
}

pub(super) fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.is_empty() || !domain.contains('.') {
        return false;
    }
    local
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-'))
        && domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        && domain
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()))
}

pub(super) fn is_cjk_url_stop(ch: char) -> bool {
    let cp = ch as u32;
    (0x3000..=0x303F).contains(&cp)
        || (0xFF01..=0xFF07).contains(&cp)
        || (0xFF0A..=0xFF0F).contains(&cp)
        || (0xFF1A..=0xFF20).contains(&cp)
        || (0xFF3B..=0xFF40).contains(&cp)
        || (0xFF5B..=0xFF65).contains(&cp)
        || matches!(
            cp,
            0x2013 | 0x2014 | 0x2018 | 0x2019 | 0x201C | 0x201D | 0x2026
        )
}
