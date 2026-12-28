//! Task completion card projection and rendering (spec 0020b).

use ratatui::text::{Line, Span};

use omnicode_sdk::events::SdkEvent;

use crate::app::TranscriptKind;
use crate::task_rows::read_output_tail;
use crate::theme::Palette;
use crate::transcript::TranscriptItem;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskCard {
    pub task_id: String,
    pub kind: String,
    pub status: String,
    pub description: String,
    pub exit_code: Option<i32>,
    pub output_path: Option<String>,
    pub preview: String,
}

impl TaskCard {
    pub fn from_event(event: &SdkEvent) -> Option<Self> {
        let task_id = event.payload.get("task_id")?.as_str()?.to_string();
        let output_path = event
            .payload
            .get("output_path")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let preview = output_path
            .as_deref()
            .and_then(|path| read_output_tail(path, 2048))
            .map(|text| text.trim_end().to_string())
            .unwrap_or_default();
        Some(Self {
            task_id,
            kind: event
                .payload
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("process")
                .to_string(),
            status: event
                .payload
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("completed")
                .to_string(),
            description: event
                .payload
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            exit_code: event
                .payload
                .get("exit_code")
                .and_then(|v| v.as_i64())
                .map(|v| v as i32),
            output_path,
            preview,
        })
    }
}

pub(crate) fn project_transcript(items: &mut Vec<TranscriptItem>, event: &SdkEvent) {
    let Some(card) = TaskCard::from_event(event) else {
        return;
    };
    if let Some(TranscriptKind::Task(existing)) = items
        .iter_mut()
        .map(|item| &mut item.kind)
        .find(|kind| matches!(kind, TranscriptKind::Task(c) if c.task_id == card.task_id))
    {
        *existing = card;
    } else {
        items.push(TranscriptItem {
            kind: TranscriptKind::Task(card),
            text: String::new(),
        });
    }
}

pub(crate) fn project_replay(out: &mut Vec<(TranscriptKind, String)>, event: &SdkEvent) {
    let Some(card) = TaskCard::from_event(event) else {
        return;
    };
    if let Some((TranscriptKind::Task(existing), _)) = out
        .iter_mut()
        .find(|(kind, _)| matches!(kind, TranscriptKind::Task(c) if c.task_id == card.task_id))
    {
        *existing = card;
    } else {
        out.push((TranscriptKind::Task(card), String::new()));
    }
}

fn clip(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        let mut out: String = flat.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

pub fn render_task_card(card: &TaskCard, width: usize, palette: &Palette) -> Vec<Line<'static>> {
    let (bullet, style) = match card.status.as_str() {
        "completed" => ("✓ ", palette.fg(palette.success)),
        "failed" | "timed_out" => ("✗ ", palette.fg(palette.error)),
        "stopped" | "killed" => ("■ ", palette.fg(palette.warning)),
        _ => ("● ", palette.bold(palette.primary)),
    };
    let mut lines = vec![Line::from("")];
    let mut headline = vec![
        Span::styled(bullet.to_string(), style),
        Span::styled(
            format!("{} {}", card.task_id, card.kind),
            palette.bold(palette.primary),
        ),
        Span::styled(format!(" — {}", card.status), style),
    ];
    if let Some(code) = card.exit_code {
        headline.push(Span::styled(
            format!(" (exit {code})"),
            palette.fg(palette.text_muted),
        ));
    }
    lines.push(Line::from(headline));
    if !card.description.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(
                "  {}",
                clip(&card.description, width.saturating_sub(4).max(20))
            ),
            palette.fg(palette.text),
        )));
    }
    if let Some(path) = &card.output_path {
        lines.push(Line::from(Span::styled(
            format!("  log: {}", clip(path, width.saturating_sub(8).max(20))),
            palette.fg(palette.text_muted),
        )));
    }
    if !card.preview.is_empty() {
        let width_chars = width.saturating_sub(6).max(20);
        for line in card.preview.lines().take(3) {
            lines.push(Line::from(Span::styled(
                format!("  {}", clip(line, width_chars)),
                palette.fg(palette.text_dim),
            )));
        }
    }
    lines
}
