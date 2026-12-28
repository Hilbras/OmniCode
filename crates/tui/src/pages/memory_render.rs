//! `/memory` page rendering (spec 0022c).

use ratatui::text::{Line, Span};

use omnicode_sdk::memory::MemoryRecord;

use super::memory::{MemoryPage, describe_scope, describe_trust};
use crate::theme::Palette;

fn clip(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Detail lines shared by `/memory show` and the page detail view.
pub fn record_lines(record: &MemoryRecord) -> Vec<String> {
    let timestamp = |ms: i64| omnicode_sdk::cron::format_schedule_time(ms, Some("UTC"));
    let mut lines = vec![
        record.content.clone(),
        String::new(),
        format!("id: {}", record.id),
        format!("scope: {}", describe_scope(&record.scope)),
        format!("trust: {}", describe_trust(record)),
        format!("provenance: {}", record.provenance.as_str()),
        format!("sensitivity: {}", record.sensitivity.as_str()),
        format!("status: {}", record.status.as_str()),
        format!("retention: {}", record.retention.as_str()),
        format!("legal_hold: {}", record.legal_hold),
        format!("created: {}", timestamp(record.created_at)),
        format!("updated: {}", timestamp(record.updated_at)),
    ];
    if let Some(used) = record.last_used_at {
        lines.push(format!("last_used: {}", timestamp(used)));
    }
    if let Some(expires) = record.expires_at {
        lines.push(format!("expires: {}", timestamp(expires)));
    }
    if !record.tags.is_empty() {
        lines.push(format!("tags: {}", record.tags.join(", ")));
    }
    if let Some(by) = &record.superseded_by {
        lines.push(format!("superseded by: {by}"));
    }
    if !record.evidence.is_empty() {
        let evidence: Vec<String> = record
            .evidence
            .iter()
            .map(|item| format!("{} ({})", item.path, item.hash))
            .collect();
        lines.push(format!("evidence: {}", evidence.join("; ")));
    }
    if record.stale {
        lines.push("stale: a cited file changed since capture".into());
    }
    lines
}

pub(crate) fn page_lines(page: &MemoryPage, width: u16, palette: &Palette) -> Vec<Line<'static>> {
    let w = (width as usize).max(40);
    let sep = "─".repeat(w.min(78));
    if let Some(row) = &page.detail {
        let mut lines = vec![
            Line::from(Span::styled(sep.clone(), palette.fg(palette.primary))),
            Line::from(vec![
                Span::styled(" Memory ", palette.bold(palette.primary)),
                Span::styled(row.record.id.clone(), palette.fg(palette.text)),
            ]),
            Line::from(Span::styled(
                " Esc/Enter back",
                palette.fg(palette.text_dim),
            )),
            Line::from(""),
        ];
        for line in record_lines(&row.record) {
            lines.push(Line::from(Span::styled(
                format!(" {}", clip(&line, w.saturating_sub(2))),
                palette.fg(palette.text),
            )));
        }
        lines.push(Line::from(Span::styled(sep, palette.fg(palette.primary))));
        return lines;
    }
    let mut lines = vec![
        Line::from(Span::styled(sep.clone(), palette.fg(palette.primary))),
        Line::from(vec![
            Span::styled(" Memories ", palette.bold(palette.primary)),
            Span::styled(
                format!("({})", page.rows.len()),
                palette.fg(palette.text_dim),
            ),
            Span::styled(
                format!(
                    "  scope={} status={}",
                    page.scope.as_deref().unwrap_or("all"),
                    page.status
                ),
                palette.fg(palette.text_muted),
            ),
        ]),
        Line::from(Span::styled(
            " ↑↓ navigate · Enter detail · C confirm · F forget · R refresh · Q/Esc close",
            palette.fg(palette.text_dim),
        )),
        Line::from(""),
    ];
    if let Some(error) = &page.error {
        lines.push(Line::from(Span::styled(
            format!("  {error}"),
            palette.fg(palette.error),
        )));
    }
    if page.rows.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No memories",
            palette.bold(palette.text),
        )));
        lines.push(Line::from(Span::styled(
            "  Nothing has been saved for this session yet.",
            palette.fg(palette.text_dim),
        )));
    } else {
        for (index, row) in page.rows.iter().enumerate() {
            let selected = index == page.selected;
            let pointer = if selected { "❯" } else { " " };
            let style = if row.record.stale {
                palette.fg(palette.warning)
            } else if selected {
                palette.bold(palette.primary)
            } else {
                palette.fg(palette.text)
            };
            let text = format!(
                " {}  {}  {}  {}  {}",
                row.record.id,
                row.scope,
                row.trust,
                row.record.status.as_str(),
                row.preview
            );
            lines.push(Line::from(vec![
                Span::styled(format!("  {pointer} "), palette.bold(palette.primary)),
                Span::styled(clip(&text, w.saturating_sub(4)), style),
            ]));
        }
    }
    if let Some(notice) = &page.notice {
        lines.push(Line::from(Span::styled(
            format!("  {notice}"),
            palette.fg(palette.warning),
        )));
    }
    lines.push(Line::from(Span::styled(sep, palette.fg(palette.primary))));
    lines
}
