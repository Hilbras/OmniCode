//! Welcome box (old `WelcomeComponent`).

use ratatui::text::{Line, Span};

use crate::state::AppState;
use crate::theme::Palette;

const WORDMARK: [&str; 5] = [
    " ████  ██   ██ ███  ██ ███   ████   ████  ███   ████",
    "██  ██ ███ ███ ████ ██  ██  ██     ██  ██ ██ ██ ██  ",
    "██  ██ ███████ ██ ████  ██  ██     ██  ██ ██ ██ ████",
    "██  ██ ██ █ ██ ██  ███  ██  ██     ██  ██ ██ ██ ██  ",
    " ████  ██   ██ ██   ██ ███   ████   ████  ███   ████",
];
const COMPACT_LOGO: [&str; 2] = ["▐█▛█▛█▌", "▐█████▌"];

// Tips live in `motion::ALL_TIPS` (weighted rotation, 10 s cadence).

/// Render the welcome box lines (old `WelcomeComponent`: full-width rounded
/// box, wordmark + title stacked on wide terminals or side-by-side compact
/// on narrow ones, bold-dim labels, blank padding rows inside the box).
pub fn welcome_lines(state: &AppState, width: usize, palette: &Palette) -> Vec<Line<'static>> {
    let mut lines = welcome_lines_inner(state, width.saturating_sub(2).max(1), palette);
    for line in &mut lines {
        line.spans.insert(0, Span::raw(" "));
    }
    lines
}

fn welcome_lines_inner(state: &AppState, width: usize, palette: &Palette) -> Vec<Line<'static>> {
    let w = width.max(1);
    if w < 24 {
        let logged_in = !state.model_alias.is_empty();
        let title = Line::from(Span::styled(
            "Welcome to Omnicode!",
            palette.bold(palette.primary),
        ));
        let prompt = if logged_in {
            Line::from(Span::styled(
                "Send /help for help information.",
                palette.fg(palette.text_dim),
            ))
        } else {
            Line::from(Span::styled(
                "Run /login or /provider to get started.",
                palette.fg(palette.warning),
            ))
        };
        let model = if logged_in {
            state.model_alias.clone()
        } else {
            "not set, run /login or /provider".to_string()
        };
        return vec![
            Line::from(""),
            title,
            prompt,
            Line::from(format!("Model: {model}")),
        ];
    }
    let inner = w.saturating_sub(4).max(1);
    let logged_in = !state.model_alias.is_empty();
    let dim = palette.fg(palette.text_dim);
    let label = palette.bold(palette.text_dim);
    let use_wordmark = inner >= 52;
    let mut header: Vec<Line<'static>> = Vec::new();
    if use_wordmark {
        for row in WORDMARK {
            header.push(Line::from(Span::styled(
                format!("{row:<inner$}"),
                palette.fg(palette.primary),
            )));
        }
        header.push(Line::from(Span::styled(
            "Welcome to Omnicode!",
            palette.fg(palette.primary),
        )));
        header.push(Line::from(Span::styled(
            if logged_in {
                "Send /help for help information.".to_string()
            } else {
                "Run /login or /provider to get started.".to_string()
            },
            dim,
        )));
    } else {
        let logo_w = COMPACT_LOGO[0].chars().count();
        let gap = "  ";
        let title_w = inner.saturating_sub(logo_w + gap.len()).max(4);
        let title: String = "Welcome to Omnicode!"
            .chars()
            .take(title_w)
            .collect::<String>();
        let hint: String = if logged_in {
            "Send /help for help information."
        } else {
            "Run /login or /provider to get started."
        }
        .chars()
        .take(title_w)
        .collect();
        header.push(Line::from(vec![
            Span::styled(
                format!("{:<logo_w$}", COMPACT_LOGO[0]),
                palette.fg(palette.primary),
            ),
            Span::raw(gap),
            Span::styled(title, palette.fg(palette.primary)),
        ]));
        header.push(Line::from(vec![
            Span::styled(
                format!("{:<logo_w$}", COMPACT_LOGO[1]),
                palette.fg(palette.primary),
            ),
            Span::raw(gap),
            Span::styled(hint, dim),
        ]));
    }
    let model_line = if logged_in {
        Line::from(vec![
            Span::styled("Model:     ", label),
            Span::styled(state.model_alias.clone(), palette.fg(palette.text)),
        ])
    } else {
        Line::from(vec![
            Span::styled("Model:     ", label),
            Span::styled(
                "not set, run /login or /provider",
                palette.fg(palette.warning),
            ),
        ])
    };
    let info = vec![
        Line::from(vec![
            Span::styled("Directory: ", label),
            Span::styled(
                state.work_dir.display().to_string(),
                palette.fg(palette.text),
            ),
        ]),
        Line::from(vec![
            Span::styled("Session:   ", label),
            Span::styled(
                state.session_id.clone().unwrap_or_default(),
                palette.fg(palette.text),
            ),
        ]),
        model_line,
        Line::from(vec![
            Span::styled("Version:   ", label),
            Span::styled(state.version.clone(), palette.fg(palette.text)),
        ]),
    ];
    let border = palette.fg(palette.primary);
    let blank = Line::from(vec![
        Span::styled("│", border),
        Span::raw(" ".repeat(w.saturating_sub(2))),
        Span::styled("│", border),
    ]);
    let mut out = vec![
        Line::from(""),
        Line::from(Span::styled(
            format!("╭{}╮", "─".repeat(w.saturating_sub(2))),
            border,
        )),
        blank.clone(),
    ];
    for line in header
        .into_iter()
        .chain(std::iter::once(Line::from("")))
        .chain(info)
    {
        let used: usize = line.spans.iter().map(|s| s.content.chars().count()).sum();
        let pad = inner.saturating_sub(used);
        let mut spans = vec![Span::styled("│", border), Span::raw("  ")];
        spans.extend(line.spans);
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(Span::styled("│", border));
        out.push(Line::from(spans));
    }
    out.push(blank);
    out.push(Line::from(Span::styled(
        format!("╰{}╯", "─".repeat(w.saturating_sub(2))),
        border,
    )));
    out.push(Line::from(""));
    out
}
