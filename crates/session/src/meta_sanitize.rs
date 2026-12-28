//! Prompt-metadata secret redaction (old `promptMetadataTextFromText`).

/// Redact bearer headers and token-shaped literals (`sk-…`, key=value secrets)
/// from a prompt snippet.
pub(crate) fn redact_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let rest = &text[i..];
        let lower = rest.to_ascii_lowercase();
        let redact_len = if lower.starts_with("authorization: bearer ")
            || lower.starts_with("authorization:bearer ")
        {
            let prefix = lower.find("bearer ").map(|p| p + 7).unwrap_or(0);
            Some(
                prefix
                    + rest[prefix..]
                        .find(char::is_whitespace)
                        .unwrap_or(rest.len() - prefix),
            )
        } else if let Some(n) = secret_kv_len(&lower) {
            Some(n)
        } else if rest.starts_with("sk-") {
            Some(rest.find(char::is_whitespace).unwrap_or(rest.len()))
        } else {
            None
        };
        match redact_len {
            Some(n) if n > 0 => {
                out.push_str("[redacted]");
                i += n;
            }
            _ => {
                let ch = rest.chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    out
}

fn secret_kv_len(lower: &str) -> Option<usize> {
    for key in [
        "api_key", "apikey", "api-key", "token", "secret", "password", "passwd", "pwd",
    ] {
        if let Some(after_key) = lower.strip_prefix(key) {
            let trimmed = after_key.trim_start();
            let sep_len = after_key.len() - trimmed.len();
            if let Some(value) = trimmed
                .strip_prefix('=')
                .or_else(|| trimmed.strip_prefix(':'))
            {
                let value = value.trim_start();
                let value_len = value.find(char::is_whitespace).unwrap_or(value.len());
                return Some(key.len() + sep_len + 1 + value_len);
            }
        }
    }
    None
}
