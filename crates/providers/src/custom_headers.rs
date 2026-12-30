//! `OMNICODE_CUSTOM_HEADERS` / per-provider custom headers (spec 0029b).
//!
//! Env format: newline-separated `Name: Value` lines (like
//! `ANTHROPIC_CUSTOM_HEADERS`); lines without a colon, empty names and
//! invalid HTTP header names/values are skipped. Casing is preserved as
//! written; HTTP header lookup is case-insensitive.

use omnicode_egress::{HeaderMap, HeaderValue, header_name, set_header};

pub const CUSTOM_HEADERS_ENV: &str = "OMNICODE_CUSTOM_HEADERS";

/// Parse newline-separated `Name: Value` custom headers.
pub fn parse_custom_headers(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        let value = value.trim();
        if name.is_empty() {
            continue;
        }
        if header_name(name).is_err() || HeaderValue::from_str(value).is_err() {
            continue;
        }
        // Last occurrence of a name wins.
        if let Some(existing) = out
            .iter_mut()
            .find(|(key, _): &&mut (String, String)| key.eq_ignore_ascii_case(name))
        {
            existing.1 = value.to_string();
        } else {
            out.push((name.to_string(), value.to_string()));
        }
    }
    out
}

/// Custom headers configured in the process environment (re-read per call).
pub fn env_custom_headers() -> Vec<(String, String)> {
    std::env::var(CUSTOM_HEADERS_ENV)
        .map(|raw| parse_custom_headers(&raw))
        .unwrap_or_default()
}

/// Apply custom headers to a request header map, skipping invalid entries.
pub fn apply_custom_headers(map: &mut HeaderMap, headers: &[(String, String)]) {
    for (name, value) in headers {
        let _ = set_header(map, name, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lines_and_skips_malformed() {
        let parsed = parse_custom_headers(
            "X-Trace: abc\n\nno-colon\n: empty-name\nX-Trim:   spaced value  \nBad Name: x\nX-Trace: override",
        );
        assert_eq!(
            parsed,
            vec![
                ("X-Trace".to_string(), "override".to_string()),
                ("X-Trim".to_string(), "spaced value".to_string()),
            ]
        );
    }

    #[test]
    fn applies_headers_to_map() {
        let mut map = HeaderMap::new();
        apply_custom_headers(&mut map, &parse_custom_headers("X-One: 1\nX-Two: 2"));
        assert_eq!(map.get("x-one").unwrap(), "1");
        assert_eq!(map.get("x-two").unwrap(), "2");
    }
}
