//! Output truncation + spill to a content-addressed file (spec 0018c):
//! head + tail with a middle-omission marker; explicit failure when the full
//! output cannot be retained.

use std::path::Path;

use crate::contract::Spill;
use crate::spill::write_spill;

/// Default model-visible tool output limit (chars), from the old contract.
pub const DEFAULT_MAX_CHARS: usize = 50_000;

/// True for native media payloads (`data:image/...`, etc.) that must not be
/// truncated as text.
pub fn is_native_media(output: &str) -> bool {
    output.starts_with("data:image/")
        || output.starts_with("data:audio/")
        || output.starts_with("data:video/")
}

/// Truncate `output` head+tail to at most `max_chars`, spilling the full text
/// when `spill_root` is provided. Spill write failures return `Err`.
pub fn truncate_head_tail(
    output: &str,
    max_chars: usize,
    spill_root: Option<&Path>,
) -> Result<(String, bool, Option<Spill>), String> {
    let max = max_chars.max(1);
    let chars = output.chars().count();
    if chars <= max || is_native_media(output) {
        return Ok((output.to_string(), false, None));
    }
    let spill = match spill_root {
        Some(root) => Some(write_spill(output, root)?),
        None => None,
    };
    let spill_note = spill
        .as_ref()
        .map(|s| format!("; full output: {}", s.path))
        .unwrap_or_default();
    let omitted = chars.saturating_sub(max);
    let marker = format!(
        "\n… [output truncated: {chars} chars total, {omitted} omitted; showing head and tail{spill_note}] …\n"
    );
    let marker_chars = marker.chars().count();
    let available = max.saturating_sub(marker_chars);
    if available < 2 {
        // Marker alone exceeds the budget: keep a bounded head-only view.
        let head: String = output.chars().take(max).collect();
        return Ok((head, true, spill));
    }
    let head_len = available / 2;
    let tail_len = available - head_len;
    let head: String = output.chars().take(head_len).collect();
    let tail: String = output
        .chars()
        .rev()
        .take(tail_len)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    Ok((format!("{head}{marker}{tail}"), true, spill))
}

/// Backwards-compatible wrapper: falls back to head+tail without a spill file
/// when the spill write fails (agent callers use [`truncate_head_tail`] so a
/// failed spill is an operational failure).
pub fn truncate(
    output: &str,
    max_chars: usize,
    spill_root: Option<&Path>,
) -> (String, bool, Option<Spill>) {
    match truncate_head_tail(output, max_chars, spill_root) {
        Ok(result) => result,
        Err(_) => truncate_head_tail(output, max_chars, None)
            .unwrap_or_else(|_| (output.to_string(), false, None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_output_untouched() {
        let (out, t, s) = truncate("hello", 100, None);
        assert_eq!(out, "hello");
        assert!(!t);
        assert!(s.is_none());
    }

    #[test]
    fn long_output_keeps_head_and_tail_with_spill() {
        let dir = tempfile::tempdir().unwrap();
        let big = format!("HEAD-{}TAIL", "a".repeat(2000));
        let (out, t, spill) = truncate(&big, 500, Some(dir.path()));
        assert!(t);
        assert!(out.chars().count() <= 500, "len {}", out.chars().count());
        assert!(out.contains("output truncated"));
        assert!(out.starts_with("HEAD-"));
        assert!(out.ends_with("TAIL"));
        let spill = spill.unwrap();
        assert_eq!(spill.total_chars, big.chars().count());
        assert_eq!(std::fs::read_to_string(&spill.path).unwrap(), big);
        assert_eq!(spill.hash.len(), 64);
    }

    #[test]
    fn spill_write_failure_is_operational_error_and_native_media_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, "x").unwrap();
        let big = "a".repeat(2000);
        let err = truncate_head_tail(&big, 500, Some(&blocker)).unwrap_err();
        assert!(err.contains("spill"), "{err}");

        let media = "data:image/png;base64,AAAA".repeat(100);
        let (out, truncated, spill) = truncate_head_tail(&media, 10, None).unwrap();
        assert_eq!(out, media);
        assert!(!truncated);
        assert!(spill.is_none());
    }
}
