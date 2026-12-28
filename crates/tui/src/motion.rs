//! Animations mirroring the old TUI: moon/braille spinners and the activity
//! pane. Weighted footer tips live in `motion_tips` and are re-exported here.

use ratatui::text::{Line, Span};

use crate::theme::Palette;

/// Spinner frame styles from the old `rendering.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpinnerStyle {
    #[default]
    Moon,
    Braille,
}

pub const BRAILLE_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
pub const BRAILLE_INTERVAL_MS: u64 = 80;
pub const MOON_FRAMES: [&str; 8] = ["🌑", "🌒", "🌓", "🌔", "🌕", "🌖", "🌗", "🌘"];
pub const MOON_INTERVAL_MS: u64 = 120;

impl SpinnerStyle {
    pub fn frames(self) -> &'static [&'static str] {
        match self {
            SpinnerStyle::Moon => &MOON_FRAMES,
            SpinnerStyle::Braille => &BRAILLE_FRAMES,
        }
    }

    pub fn interval_ms(self) -> u64 {
        match self {
            SpinnerStyle::Moon => MOON_INTERVAL_MS,
            SpinnerStyle::Braille => BRAILLE_INTERVAL_MS,
        }
    }

    /// Frame for a wall-clock timestamp (deterministic; drives redraw timing).
    pub fn frame_at(self, now_ms: u64) -> &'static str {
        let frames = self.frames();
        frames[((now_ms / self.interval_ms()) as usize) % frames.len()]
    }

    /// Milliseconds until the next frame boundary (1..=interval).
    pub fn next_frame_in(self, now_ms: u64) -> u64 {
        let interval = self.interval_ms();
        interval - (now_ms % interval)
    }
}

/// Turn-level activity shown above the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActivityMode {
    #[default]
    Hidden,
    /// Waiting for the model response — moon spinner, no label.
    Waiting,
    /// Streaming / running tools — braille spinner + `Working…`.
    Thinking,
    /// Tool batch running — moon spinner, no label.
    Tool,
}

impl ActivityMode {
    pub fn style(self) -> SpinnerStyle {
        match self {
            ActivityMode::Thinking => SpinnerStyle::Braille,
            _ => SpinnerStyle::Moon,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ActivityMode::Thinking => "Working…",
            _ => "",
        }
    }

    pub fn is_visible(self) -> bool {
        self != ActivityMode::Hidden
    }
}

/// Render the activity pane: blank spacer + spinner line (+ tip).
pub fn activity_lines(
    mode: ActivityMode,
    working_tip: Option<&str>,
    now_ms: u64,
    palette: &Palette,
    width: usize,
) -> Vec<Line<'static>> {
    if !mode.is_visible() {
        return Vec::new();
    }
    let style = mode.style();
    let frame = style.frame_at(now_ms);
    let frame_style = if style == SpinnerStyle::Braille {
        palette.fg(palette.primary)
    } else {
        palette.fg(palette.text)
    };
    let label = mode.label();
    let tip = working_tip
        .filter(|t| !t.is_empty())
        .map(|t| format!(" · Tip: {t}"))
        .unwrap_or_default();
    let base_len = 1
        + frame.chars().count()
        + if label.is_empty() {
            0
        } else {
            1 + label.chars().count()
        };
    let remaining = width.saturating_sub(base_len);
    let tip_clipped: String = tip.chars().take(remaining).collect();
    let mut spans = vec![Span::raw(" "), Span::styled(frame.to_string(), frame_style)];
    if !label.is_empty() {
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            label.to_string(),
            if style == SpinnerStyle::Braille {
                palette.fg(palette.primary)
            } else {
                palette.fg(palette.text)
            },
        ));
    }
    if !tip_clipped.is_empty() {
        spans.push(Span::styled(tip_clipped, palette.fg(palette.text_dim)));
    }
    vec![Line::from(""), Line::from(spans)]
}

/// Render the live thinking block: braille spinner + `thinking…`, last lines.
pub fn live_thinking_lines(
    text: &str,
    now_ms: u64,
    palette: &Palette,
    width: usize,
    max_lines: usize,
) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from("")];
    let frame = SpinnerStyle::Braille.frame_at(now_ms);
    lines.push(Line::from(vec![
        Span::raw(" "),
        Span::styled(frame.to_string(), palette.fg(palette.text_dim)),
        Span::raw(" "),
        Span::styled("thinking…".to_string(), palette.fg(palette.text_dim)),
    ]));
    let wrapped = wrap_dim_lines(text, width.saturating_sub(3), max_lines);
    for row in wrapped {
        lines.push(Line::from(Span::styled(
            format!("   {row}"),
            palette.italic(palette.text_dim),
        )));
    }
    lines
}

/// Take the last `max_lines` wrapped rows (live thinking preview).
///
/// Word-wraps like the old `Text` component (no mid-word breaks unless a
/// single word is wider than the row), skipping blank source lines.
pub fn wrap_dim_lines(text: &str, width: usize, max_lines: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rows: Vec<String> = Vec::new();
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        rows.extend(crate::markdown::render::wrap_plain(trimmed, width));
    }
    if rows.len() > max_lines {
        rows.split_off(rows.len() - max_lines)
    } else {
        rows
    }
}

/// Finalized thinking lines: `● ` marker, up to 2 preview rows, expand hint.
pub fn thinking_block_lines(
    text: &str,
    palette: &Palette,
    width: usize,
    expanded: bool,
) -> Vec<Line<'static>> {
    let preview = 2usize;
    let all = wrap_dim_lines(text, width.saturating_sub(3), usize::MAX);
    let shown = if expanded {
        all.len()
    } else {
        all.len().min(preview)
    };
    let mut lines = Vec::new();
    lines.push(Line::from(""));
    for (i, row) in all.iter().take(shown).enumerate() {
        let prefix = if i == 0 { " ● " } else { "   " };
        lines.push(Line::from(Span::styled(
            format!("{prefix}{row}"),
            palette.italic(palette.text_dim),
        )));
    }
    if !expanded && all.len() > preview {
        let remaining = all.len() - preview;
        lines.push(Line::from(Span::styled(
            format!("   … ({remaining} more lines, ctrl+o to expand)"),
            palette.fg(palette.text_muted),
        )));
    }
    lines
}

pub use crate::motion_tips::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spinner_frames_advance_on_interval() {
        assert_eq!(SpinnerStyle::Braille.frame_at(0), "⠋");
        assert_eq!(SpinnerStyle::Braille.frame_at(80), "⠙");
        assert_eq!(SpinnerStyle::Braille.frame_at(80 * 10), "⠋");
        assert_eq!(SpinnerStyle::Moon.frame_at(0), "🌑");
        assert_eq!(SpinnerStyle::Moon.frame_at(120), "🌒");
        assert_eq!(SpinnerStyle::Braille.next_frame_in(30), 50);
        assert_eq!(SpinnerStyle::Moon.next_frame_in(120), 120);
    }

    #[test]
    fn weighted_tips_follow_swrr_and_rotate() {
        let seq = build_weighted_tips(ALL_TIPS);
        // Total weight = sum of priorities of the 21 tips.
        let total: u32 = ALL_TIPS.iter().map(|t| t.priority.max(1)).sum();
        assert_eq!(seq.len(), total as usize);
        // Higher-priority tips appear proportionally more often.
        let high = seq
            .iter()
            .filter(|t| t.text.starts_with("/compact"))
            .count();
        let low = seq.iter().filter(|t| t.text.starts_with("ctrl+c")).count();
        assert_eq!(high, 2);
        assert_eq!(low, 1);
        // Solo tips never pair with a neighbour.
        let solo_index = ALL_TIPS
            .iter()
            .position(|t| t.text.starts_with("ctrl-s"))
            .unwrap();
        // Find an index in the rotation where that tip is current.
        let rotation = build_weighted_tips(ALL_TIPS);
        let idx = rotation
            .iter()
            .position(|t| t.text.starts_with("ctrl-s"))
            .unwrap() as u64;
        let _ = solo_index;
        let (primary, pair) = tips_for_index(ALL_TIPS, idx);
        assert!(primary.starts_with("ctrl-s"));
        assert!(pair.is_none());
    }

    #[test]
    fn footer_tip_changes_every_ten_seconds() {
        let a = footer_tip_for(0, 200);
        let b = footer_tip_for(5_000, 200);
        let c = footer_tip_for(10_000, 200);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.chars().count() <= 200);
        assert_eq!(next_rotation_in(0), 10_000);
        assert_eq!(next_rotation_in(9_500), 500);
    }

    #[test]
    fn activity_lines_have_spinner_and_tip() {
        let palette = Palette::dark();
        assert!(activity_lines(ActivityMode::Hidden, None, 0, &palette, 80).is_empty());
        let lines = activity_lines(
            ActivityMode::Thinking,
            Some("ctrl-s to add guidance"),
            80,
            &palette,
            80,
        );
        let text = lines
            .iter()
            .flat_map(|l| l.spans.iter())
            .map(|s| s.content.clone())
            .collect::<String>();
        assert!(text.contains("⠙"), "{text}");
        assert!(text.contains("Working…"), "{text}");
        assert!(text.contains("· Tip: ctrl-s to add guidance"), "{text}");
    }

    #[test]
    fn thinking_preview_truncates_and_expand_shows_all() {
        let palette = Palette::dark();
        let text = "line one\nline two\nline three\nline four";
        let collapsed = thinking_block_lines(text, &palette, 60, false);
        let joined = collapsed
            .iter()
            .flat_map(|l| l.spans.iter())
            .map(|s| s.content.clone())
            .collect::<String>();
        assert!(joined.contains("line one"), "{joined}");
        assert!(
            joined.contains("2 more lines, ctrl+o to expand"),
            "{joined}"
        );
        let expanded = thinking_block_lines(text, &palette, 60, true);
        let joined = expanded
            .iter()
            .flat_map(|l| l.spans.iter())
            .map(|s| s.content.clone())
            .collect::<String>();
        assert!(joined.contains("line four"), "{joined}");
        assert!(!joined.contains("ctrl+o"), "{joined}");
    }
}

#[cfg(test)]
mod wrap_tests {
    use super::*;

    #[test]
    fn thinking_wrap_keeps_words_whole() {
        let rows = wrap_dim_lines(
            "The user wants a brief and friendly answer.",
            18,
            usize::MAX,
        );
        assert!(
            rows.iter()
                .all(|r| !r.starts_with(' ') && !r.ends_with(' ')),
            "{rows:?}"
        );
        for row in &rows {
            assert!(row.chars().count() <= 18, "{row:?}");
        }
        // No mid-word split: rejoining equals the original sentence.
        assert_eq!(
            rows.join(" "),
            "The user wants a brief and friendly answer."
        );
    }
}
