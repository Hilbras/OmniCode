//! `/context` — the context window a model is allowed to fill (old TUI parity).
//!
//! Writes `[model].context_window` (tokens; 0 = reset to unknown) to
//! `config.toml`. Accepts `200000`, `200k`, `1M`, underscores, decimals, and
//! `reset`. With no argument it lists the current window and model.

use crate::app::{App, TranscriptKind};

/// Parse a token count like `200000`, `200k`, `1M`, `1_000_000`.
pub fn parse_context_size(raw: &str) -> Option<u64> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    let (num, suffix) = match t.chars().last() {
        Some(c) if c.is_ascii_alphabetic() => (&t[..t.len() - 1], c.to_ascii_lowercase()),
        _ => (t, ' '),
    };
    let mult: u64 = match suffix {
        ' ' => 1,
        'k' => 1_000,
        'm' => 1_000_000,
        'g' => 1_000_000_000,
        _ => return None,
    };
    let cleaned: String = num.chars().filter(|c| *c != '_').collect();
    if cleaned.is_empty() {
        return None;
    }
    let value: f64 = cleaned.parse().ok()?;
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let scaled = value * mult as f64;
    if !scaled.is_finite() || scaled < 1.0 || scaled > u64::MAX as f64 {
        return None;
    }
    let out = scaled.round() as u64;
    (out >= 1).then_some(out)
}

/// Old `formatContextSize`: `<trimmed count> tokens`.
pub fn format_context_size(tokens: u64) -> String {
    format!("{} tokens", crate::footer::format_token_count(tokens))
}

impl App {
    /// `/context [size|reset]` — show or set the selected model's context window.
    pub fn handle_context_command(&mut self, args: &str) {
        let trimmed = args.trim();
        let alias = if self.state.model_alias.is_empty() {
            "model: not set".to_string()
        } else {
            self.state.model_alias.clone()
        };
        if trimmed.is_empty() {
            let window = self.state.max_context_tokens;
            let desc = if window > 0 {
                format_context_size(window)
            } else {
                "No context window declared".to_string()
            };
            let used = self.state.context_tokens;
            let detail = if window > 0 && used > 0 {
                let pct = crate::footer::usage_percent(used, window);
                format!(
                    "\nIn use: {pct}% ({} / {})",
                    crate::footer::format_token_count(used),
                    crate::footer::format_token_count(window)
                )
            } else if used > 0 {
                format!(
                    "\nIn use: {} tokens",
                    crate::footer::format_token_count(used)
                )
            } else {
                String::new()
            };
            self.add_transcript(
                TranscriptKind::Info,
                format!(
                    "Context window for {alias}: {desc}{detail}\nSet with /context 200k (or 200000, 1M, reset)."
                ),
            );
            return;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower == "reset" {
            self.state.config.model.context_window = 0;
            self.state.save_config();
            self.state.refresh_context_window();
            self.add_transcript(
                TranscriptKind::Notice,
                format!("Context window for {alias} reset (no window declared)."),
            );
            return;
        }
        let Some(next) = parse_context_size(trimmed) else {
            self.add_transcript(
                TranscriptKind::Error,
                format!(
                    "\"{trimmed}\" is not a context window — use a token count like 200000, 200k or 1M, or \"reset\"."
                ),
            );
            return;
        };
        if self.state.max_context_tokens == next {
            self.add_transcript(
                TranscriptKind::Info,
                format!("{alias} already uses {}.", format_context_size(next)),
            );
            return;
        }
        self.state.max_context_tokens = next;
        self.state.config.model.context_window = next;
        self.state.save_config();
        self.add_transcript(
            TranscriptKind::Notice,
            format!(
                "Context window for {alias} set to {}. Compaction and the usage meter follow it.",
                format_context_size(next)
            ),
        );
    }
}

/// Old `usagePercent`: ceil so any non-zero usage shows at least 1%, clamped.
pub fn usage_percent(used: u64, max: u64) -> u64 {
    if max == 0 {
        return 0;
    }
    (((used as f64 / max as f64) * 100.0).ceil() as u64).min(100)
}

/// Old `/status` + `/usage` "Context window" section:
///   with a window:  `[███░░░░░░░░░░░░░░░░░]   23%  (45k / 200k)`
///   without:        `45k used  (no context window declared — set one with /context)`
pub fn status_context_lines(tokens: u64, max_tokens: u64) -> String {
    use crate::footer::{format_token_count, usage_percent};
    const WIDTH: usize = 20;
    if max_tokens > 0 {
        let ratio = (tokens as f64 / max_tokens as f64).clamp(0.0, 1.0);
        let filled = (ratio * WIDTH as f64).round() as usize;
        let bar = format!(
            "{}{}",
            "█".repeat(filled.min(WIDTH)),
            "░".repeat(WIDTH.saturating_sub(filled))
        );
        let pct = usage_percent(tokens, max_tokens);
        format!(
            "Context window\n  {bar}  {:>5}%  ({} / {})",
            pct,
            format_token_count(tokens),
            format_token_count(max_tokens)
        )
    } else {
        format!(
            "Context window\n  {} used  (no context window declared — set one with /context)",
            format_token_count(tokens)
        )
    }
}

/// Old `ratioSeverity`: 0–84% ok, 85%+ danger, 50%+ warn (colour thresholds).
pub fn ratio_severity(ratio: f64) -> &'static str {
    if ratio >= 0.85 {
        "danger"
    } else if ratio >= 0.5 {
        "warn"
    } else {
        "ok"
    }
}
