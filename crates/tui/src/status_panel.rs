//! `/status` report panel (old `StatusPanelComponent` / `buildStatusReportLines`).

use ratatui::text::{Line, Span};

use crate::state::{AppState, permission_copy, pretty_model};
use crate::theme::Palette;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusReport {
    pub version: String,
    pub model: String,
    pub work_dir: String,
    pub permission: String,
    pub plan_mode: bool,
    pub tower_available: bool,
    pub tower_mode: bool,
    pub session_id: Option<String>,
    pub title: Option<String>,
    pub warning: Option<String>,
    pub context_tokens: u64,
    pub max_context_tokens: u64,
}

impl StatusReport {
    pub fn from_state(state: &AppState, warning: Option<String>) -> Self {
        let model = if state.model_alias.trim().is_empty() {
            "not set".to_string()
        } else {
            let short = state
                .model_alias
                .rsplit('/')
                .next()
                .unwrap_or(&state.model_alias);
            let effort = if state.thinking_effort.trim().is_empty() {
                "on"
            } else {
                state.thinking_effort.trim()
            };
            format!("{} (thinking {effort})", pretty_model(short))
        };
        let (permission, _) = permission_copy(state.permission_mode);
        let title = state
            .session_id
            .as_deref()
            .and_then(|id| {
                state
                    .store()
                    .and_then(|store| store.open_session(id).ok())
                    .map(|meta| meta.title)
            })
            .filter(|t| !t.trim().is_empty());
        Self {
            version: state.version.clone(),
            model,
            work_dir: state.work_dir.display().to_string(),
            permission: permission.to_string(),
            plan_mode: state.plan_mode,
            tower_available: true,
            tower_mode: state.tower_mode,
            session_id: state.session_id.clone(),
            title,
            warning,
            context_tokens: state.context_tokens,
            max_context_tokens: state.max_context_tokens,
        }
    }
}

pub fn render_report(report: &StatusReport, palette: &Palette) -> Vec<Line<'static>> {
    let header = Line::from(vec![
        Span::styled(">_ Omnicode", palette.bold(palette.primary)),
        Span::raw(" "),
        Span::styled(
            format!("(v{})", report.version),
            palette.fg(palette.text_dim),
        ),
    ]);
    let mut lines = vec![header, Line::from("")];
    let mut rows: Vec<(String, String, bool)> = vec![
        ("Model".into(), report.model.clone(), false),
        ("Directory".into(), report.work_dir.clone(), false),
        ("Permissions".into(), report.permission.clone(), false),
        (
            "Plan mode".into(),
            if report.plan_mode {
                "on".into()
            } else {
                "off".into()
            },
            false,
        ),
    ];
    if report.tower_available {
        rows.push((
            "Tower mode".into(),
            if report.tower_mode {
                "on".into()
            } else {
                "off".into()
            },
            false,
        ));
    }
    rows.push((
        "Session".into(),
        report.session_id.clone().unwrap_or_else(|| "none".into()),
        false,
    ));
    if let Some(title) = report.title.as_deref().filter(|t| !t.trim().is_empty()) {
        rows.push(("Title".into(), title.to_string(), false));
    }
    if let Some(warning) = report.warning.as_deref().filter(|w| !w.trim().is_empty()) {
        rows.push(("Warning".into(), warning.to_string(), true));
    }
    let label_width = rows
        .iter()
        .map(|(label, _, _)| label.len())
        .max()
        .unwrap_or(10)
        .max(10);
    for (label, value, is_error) in rows {
        let style = if is_error {
            palette.fg(palette.error)
        } else {
            palette.fg(palette.text)
        };
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(
                format!("{label:<label_width$}"),
                palette.fg(palette.text_dim),
            ),
            Span::raw("  "),
            Span::styled(value, style),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Context window",
        palette.bold(palette.primary),
    )));
    if report.max_context_tokens > 0 {
        let ratio = report.context_tokens as f64 / report.max_context_tokens as f64;
        let pct =
            crate::context_cmd::usage_percent(report.context_tokens, report.max_context_tokens);
        let bar = crate::usage_panel::progress_bar(ratio.clamp(0.0, 1.0), 20);
        let sev = crate::usage_panel::ratio_severity(ratio);
        let color = match sev {
            2 => palette.error,
            1 => palette.warning,
            _ => palette.success,
        };
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(bar, palette.fg(color)),
            Span::raw("  "),
            Span::styled(format!("{pct:>5}%"), palette.fg(palette.text)),
            Span::raw("  "),
            Span::styled(
                format!(
                    "({} / {})",
                    crate::footer::format_token_count(report.context_tokens),
                    crate::footer::format_token_count(report.max_context_tokens)
                ),
                palette.fg(palette.text_dim),
            ),
        ]));
    } else {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(
                format!(
                    "{} used",
                    crate::footer::format_token_count(report.context_tokens)
                ),
                palette.fg(palette.text),
            ),
            Span::raw("  "),
            Span::styled(
                "(no context window declared — set one with /context)".to_string(),
                palette.fg(palette.text_dim),
            ),
        ]));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_renders_old_rows_and_context_bar() {
        let report = StatusReport {
            version: "0.1.0".into(),
            model: "Claude Sonnet 4.5 (thinking high)".into(),
            work_dir: "/tmp/work".into(),
            permission: "Never Ask".into(),
            plan_mode: true,
            tower_available: true,
            tower_mode: false,
            session_id: Some("s-1".into()),
            title: Some("Demo".into()),
            warning: None,
            context_tokens: 45_000,
            max_context_tokens: 200_000,
        };
        let text: String = render_report(&report, &Palette::dark())
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains(">_ Omnicode (v0.1.0)"), "{text}");
        assert!(text.contains("Model        Claude Sonnet 4.5"), "{text}");
        assert!(text.contains("Permissions  Never Ask"), "{text}");
        assert!(text.contains("Plan mode    on"), "{text}");
        assert!(text.contains("Tower mode   off"), "{text}");
        assert!(text.contains("Title        Demo"), "{text}");
        assert!(text.contains("Context window"), "{text}");
        assert!(text.contains("23%"), "{text}");
        assert!(text.contains("45k / 200k"), "{text}");
    }
}
