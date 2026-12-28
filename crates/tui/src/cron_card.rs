//! Cron transcript card (old `CronMessageComponent`): live `cron_fired` and
//! replay projection, envelope stripping and old bullet/detail/prompt layout.

use ratatui::text::{Line, Span};

use omnicode_sdk::events::SdkEvent;

use crate::app::TranscriptKind;
use crate::theme::Palette;
use crate::transcript::TranscriptItem;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronCard {
    pub job_id: Option<String>,
    pub cron: Option<String>,
    pub recurring: Option<bool>,
    pub coalesced_count: Option<usize>,
    pub stale: bool,
    pub missed_count: Option<usize>,
    pub prompt: String,
}

fn str_field(value: &serde_json::Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(|v| v.as_str()))
        .map(str::to_string)
}

fn count_field(value: &serde_json::Value, keys: &[&str]) -> Option<usize> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(|v| v.as_u64()))
        .map(|n| n as usize)
}

impl CronCard {
    /// Build from a live or replay durable `cron_fired` / legacy `cron_missed`
    /// event. Unknown/absent fields fall back to the old defaults.
    pub fn from_event(event: &SdkEvent) -> Option<Self> {
        let kind = event.kind.as_str();
        let fired = matches!(kind, "cron_fired" | "cron.fired");
        let missed = matches!(kind, "cron_missed" | "cron.missed");
        if !fired && !missed {
            return None;
        }
        let payload = &event.payload;
        let origin = payload.get("origin").unwrap_or(payload);
        let prompt = str_field(payload, &["prompt", "text"]).unwrap_or_default();
        let missed_count = if missed {
            count_field(payload, &["missed_count", "missedCount", "count"])
                .or_else(|| count_field(origin, &["missedCount", "missed_count", "count"]))
                .or(Some(1))
        } else {
            count_field(payload, &["missed_count", "missedCount"])
                .or_else(|| count_field(origin, &["missedCount", "missed_count"]))
        };
        Some(Self {
            job_id: str_field(origin, &["jobId", "job_id"]),
            cron: str_field(origin, &["cron"]),
            recurring: origin.get("recurring").and_then(|v| v.as_bool()),
            coalesced_count: count_field(origin, &["coalescedCount", "coalesced_count"]),
            stale: origin
                .get("stale")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            missed_count,
            prompt,
        })
    }

    /// Old replay path: `prompt_submitted` messages carrying an internal
    /// `cron_job` / `cron_missed` origin (older wire logs without `cron_fired`).
    pub fn from_prompt_origin(event: &SdkEvent) -> Option<Self> {
        if event.kind != "prompt_submitted" {
            return None;
        }
        let origin = event.payload.get("origin")?;
        let origin_kind = origin.get("kind").and_then(|v| v.as_str())?;
        let text = event
            .payload
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        match origin_kind {
            "cron_job" => Some(Self {
                job_id: str_field(origin, &["jobId", "job_id"]),
                cron: str_field(origin, &["cron"]),
                recurring: origin.get("recurring").and_then(|v| v.as_bool()),
                coalesced_count: count_field(origin, &["coalescedCount", "coalesced_count"]),
                stale: origin
                    .get("stale")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                missed_count: count_field(origin, &["missedCount", "missed_count"]),
                prompt: extract_cron_prompt(text),
            }),
            "cron_missed" => Some(Self {
                job_id: None,
                cron: None,
                recurring: None,
                coalesced_count: None,
                stale: false,
                missed_count: count_field(origin, &["count", "missedCount"]),
                prompt: strip_cron_envelope(text),
            }),
            _ => None,
        }
    }
}

/// Extract the `<prompt>...</prompt>` body from a `<cron-fire>` envelope.
pub fn extract_cron_prompt(text: &str) -> String {
    let open = "<prompt>\n";
    let close = "\n</prompt>";
    if let Some(start) = text.find(open) {
        let body_start = start + open.len();
        if let Some(end) = text.rfind(close)
            && end >= body_start
        {
            return text[body_start..end].to_string();
        }
    }
    strip_cron_envelope(text)
}

fn strip_cron_envelope(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() >= 2
        && lines[0].starts_with("<cron-fire ")
        && lines.last() == Some(&"</cron-fire>")
    {
        return lines[1..lines.len() - 1].join("\n");
    }
    text.to_string()
}

/// Detail line (old `cronDetail`): raw cron | job <id> | one-shot | N fires
/// coalesced | N missed | final delivery.
pub fn cron_detail(card: &CronCard) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(cron) = card.cron.as_deref().filter(|s| !s.is_empty()) {
        parts.push(cron.to_string());
    }
    if let Some(id) = card.job_id.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("job {id}"));
    }
    if card.recurring == Some(false) {
        parts.push("one-shot".into());
    }
    if let Some(n) = card.coalesced_count.filter(|n| *n > 1) {
        parts.push(format!("{n} fires coalesced"));
    }
    if let Some(n) = card.missed_count {
        parts.push(format!("{n} missed"));
    }
    if card.stale {
        parts.push("final delivery".into());
    }
    (!parts.is_empty()).then(|| parts.join(" | "))
}

pub(crate) fn project_transcript(items: &mut Vec<TranscriptItem>, event: &SdkEvent) {
    let Some(card) = CronCard::from_event(event) else {
        return;
    };
    items.push(TranscriptItem {
        kind: TranscriptKind::Cron(card),
        text: String::new(),
    });
}

pub(crate) fn project_replay(out: &mut Vec<(TranscriptKind, String)>, event: &SdkEvent) {
    let Some(card) = CronCard::from_event(event) else {
        return;
    };
    out.push((TranscriptKind::Cron(card), String::new()));
}

/// Old `CronMessageComponent` layout: blank spacer, `● <title>` (bold accent,
/// warning for stale/missed), dim ` | `-joined detail, then indented prompt.
pub fn render_cron_card(card: &CronCard, width: usize, palette: &Palette) -> Vec<Line<'static>> {
    let width = width.max(1);
    let missed = card.missed_count.is_some();
    let title = if missed {
        "Missed scheduled reminders"
    } else {
        "Scheduled reminder fired"
    };
    let token = if missed || card.stale {
        palette.warning
    } else {
        palette.accent
    };
    let content_w = width.saturating_sub(2).max(1);
    let mut lines = vec![Line::from("")];
    for (index, row) in crate::markdown::wrap_plain(title, content_w)
        .into_iter()
        .enumerate()
    {
        let prefix = if index == 0 { "● " } else { "  " };
        lines.push(Line::from(vec![
            Span::styled(prefix.to_string(), palette.bold(token)),
            Span::styled(row, palette.bold(token)),
        ]));
    }
    if let Some(detail) = cron_detail(card) {
        for row in crate::markdown::wrap_plain(&detail, content_w) {
            lines.push(Line::from(Span::styled(
                format!("  {row}"),
                palette.fg(palette.text_dim),
            )));
        }
    }
    for row in crate::markdown::wrap_plain(&card.prompt, content_w) {
        lines.push(Line::from(Span::styled(
            format!("  {row}"),
            palette.fg(palette.text),
        )));
    }
    lines
}
