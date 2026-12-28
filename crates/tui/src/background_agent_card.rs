//! Background-agent lifecycle transcript card (old
//! `BackgroundAgentStatusComponent` + `formatBackgroundAgentTranscript`).

use ratatui::text::{Line, Span};
use serde_json::Value;

use crate::theme::Palette;

const MAX_FIELD: usize = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundPhase {
    Started,
    Completed,
    Failed,
    Killed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundAgentStatus {
    pub agent_id: String,
    pub phase: BackgroundPhase,
    pub headline: String,
    pub detail: Option<String>,
    pub agent_name: String,
    pub description: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl BackgroundAgentStatus {
    pub fn from_spawn_payload(payload: &Value) -> Option<Self> {
        let agent_id = payload.get("agent_id")?.as_str()?.to_string();
        let agent_name = payload
            .get("subagent_type")
            .and_then(Value::as_str)
            .unwrap_or("agent")
            .to_string();
        let description = payload
            .get("description")
            .and_then(Value::as_str)
            .and_then(normalize);
        let model = payload
            .get("model")
            .and_then(|m| {
                m.as_str()
                    .map(str::to_string)
                    .or_else(|| m.get("model").and_then(Value::as_str).map(str::to_string))
            })
            .and_then(|s| normalize(&s));
        let effort = payload
            .get("model")
            .and_then(|m| m.get("effort"))
            .and_then(Value::as_str)
            .filter(|e| !matches!(*e, "" | "off" | "on"))
            .and_then(normalize);
        let mut status = Self {
            agent_id,
            phase: BackgroundPhase::Started,
            headline: String::new(),
            detail: None,
            agent_name,
            description,
            model,
            effort,
        };
        status.headline = format!("{} started in background", status.subject());
        status.detail = status.detail_parts(None);
        Some(status)
    }

    pub fn completed_from(prev: &Self, payload: &Value) -> Self {
        let mut next = prev.clone();
        next.phase = BackgroundPhase::Completed;
        next.headline = format!("{} completed in background", prev.subject());
        next.detail = prev.detail_parts(None);
        let _ = payload;
        next
    }

    pub fn failed_from(prev: &Self, payload: &Value) -> Self {
        let mut next = prev.clone();
        next.phase = BackgroundPhase::Failed;
        next.headline = format!("{} failed in background", prev.subject());
        let error = payload
            .get("error")
            .and_then(Value::as_str)
            .and_then(normalize);
        next.detail = prev.detail_parts(error.as_deref());
        next
    }

    pub fn killed_from(prev: &Self) -> Self {
        let mut next = prev.clone();
        next.phase = BackgroundPhase::Killed;
        next.headline = format!("{} stopped", prev.subject());
        next.detail = prev.detail_parts(None);
        next
    }

    fn subject(&self) -> String {
        let name = normalize(&self.agent_name);
        match name {
            Some(name) => format!("{name} agent"),
            None => "agent".to_string(),
        }
    }

    fn detail_parts(&self, tail: Option<&str>) -> Option<String> {
        let parts: Vec<String> = [
            self.model.clone(),
            self.effort.clone(),
            self.description.clone(),
            tail.map(str::to_string),
        ]
        .into_iter()
        .flatten()
        .filter(|p| !p.trim().is_empty())
        .collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

fn normalize(value: &str) -> Option<String> {
    let collapsed = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    if collapsed.chars().count() <= MAX_FIELD {
        return Some(collapsed);
    }
    Some(format!(
        "{}…",
        collapsed.chars().take(MAX_FIELD - 1).collect::<String>()
    ))
}

/// Render the old two-line card: blank row, colored bullet + headline with
/// dim `(detail)` appended.
pub fn render_background_agent(
    card: &BackgroundAgentStatus,
    width: usize,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let (bullet, style) = match card.phase {
        BackgroundPhase::Started => ("● ", palette.fg(palette.primary)),
        BackgroundPhase::Completed => ("● ", palette.fg(palette.success)),
        BackgroundPhase::Failed | BackgroundPhase::Killed => ("✗ ", palette.fg(palette.error)),
    };
    let detail = card
        .detail
        .as_deref()
        .filter(|d| !d.is_empty())
        .map(|d| format!(" ({d})"))
        .unwrap_or_default();
    let text = format!("{}{}{}", card.headline, detail, "");
    let raw = format!("{bullet}{text}");
    let clipped: String = if crate::markdown::display_width(&raw) <= width {
        raw
    } else {
        let mut out = String::new();
        let mut used = 0usize;
        for ch in raw.chars() {
            let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if used + cw + 1 > width {
                break;
            }
            out.push(ch);
            used += cw;
        }
        out.push('…');
        out
    };
    let headline_style = match card.phase {
        BackgroundPhase::Started => palette.fg(palette.primary),
        BackgroundPhase::Completed => palette.fg(palette.success),
        BackgroundPhase::Failed | BackgroundPhase::Killed => palette.fg(palette.error),
    };
    // Rebuild spans cleanly when clipping did not cut inside the prefix.
    let mut spans = vec![Span::raw(" "), Span::styled(bullet.to_string(), style)];
    if clipped.starts_with(bullet) {
        let rest = clipped.strip_prefix(bullet).unwrap_or("");
        if let Some(without) = rest.strip_suffix(&detail) {
            spans.push(Span::styled(without.to_string(), headline_style));
            if !detail.is_empty() {
                spans.push(Span::styled(detail.clone(), palette.fg(palette.text_dim)));
            }
        } else {
            spans.push(Span::styled(rest.to_string(), headline_style));
        }
    } else {
        spans.push(Span::styled(clipped, headline_style));
    }
    vec![Line::from(""), Line::from(spans)]
}

/// Project one durable agent lifecycle event into the live transcript.
/// Returns true when the event belongs to a background agent (and was
/// rendered as the old `BackgroundAgentStatusComponent` card).
pub(crate) fn project_transcript(
    items: &mut Vec<crate::transcript::TranscriptItem>,
    event: &omnicode_sdk::events::SdkEvent,
) -> bool {
    match event.kind.as_str() {
        "agent_spawned"
            if event.payload.get("background").and_then(Value::as_bool) == Some(true) =>
        {
            let Some(card) = BackgroundAgentStatus::from_spawn_payload(&event.payload) else {
                return false;
            };
            items.push(crate::transcript::TranscriptItem {
                kind: crate::app::TranscriptKind::BackgroundAgent(Box::new(card)),
                text: String::new(),
            });
            true
        }
        "agent_completed" | "agent_failed" => {
            let Some(agent_id) = event.payload.get("agent_id").and_then(Value::as_str) else {
                return false;
            };
            let Some(prev) = find_previous_background(items, agent_id) else {
                return false;
            };
            let card = if event.kind == "agent_completed" {
                if event.payload.get("stopped").and_then(Value::as_bool) == Some(true) {
                    BackgroundAgentStatus::killed_from(&prev)
                } else {
                    BackgroundAgentStatus::completed_from(&prev, &event.payload)
                }
            } else {
                BackgroundAgentStatus::failed_from(&prev, &event.payload)
            };
            items.push(crate::transcript::TranscriptItem {
                kind: crate::app::TranscriptKind::BackgroundAgent(Box::new(card)),
                text: String::new(),
            });
            true
        }
        _ => false,
    }
}

pub(crate) fn project_replay(
    out: &mut Vec<(crate::app::TranscriptKind, String)>,
    event: &omnicode_sdk::events::SdkEvent,
) -> bool {
    match event.kind.as_str() {
        "agent_spawned"
            if event.payload.get("background").and_then(Value::as_bool) == Some(true) =>
        {
            let Some(card) = BackgroundAgentStatus::from_spawn_payload(&event.payload) else {
                return false;
            };
            out.push((
                crate::app::TranscriptKind::BackgroundAgent(Box::new(card)),
                String::new(),
            ));
            true
        }
        "agent_completed" | "agent_failed" => {
            let Some(agent_id) = event.payload.get("agent_id").and_then(Value::as_str) else {
                return false;
            };
            let prev = out.iter().rev().find_map(|(kind, _)| match kind {
                crate::app::TranscriptKind::BackgroundAgent(card) if card.agent_id == agent_id => {
                    Some((**card).clone())
                }
                _ => None,
            });
            let Some(prev) = prev else {
                return false;
            };
            let card = if event.kind == "agent_completed" {
                if event.payload.get("stopped").and_then(Value::as_bool) == Some(true) {
                    BackgroundAgentStatus::killed_from(&prev)
                } else {
                    BackgroundAgentStatus::completed_from(&prev, &event.payload)
                }
            } else {
                BackgroundAgentStatus::failed_from(&prev, &event.payload)
            };
            out.push((
                crate::app::TranscriptKind::BackgroundAgent(Box::new(card)),
                String::new(),
            ));
            true
        }
        _ => false,
    }
}

/// Find the most recent background-status card for `agent_id`.
pub(crate) fn find_previous_background(
    items: &[crate::transcript::TranscriptItem],
    agent_id: &str,
) -> Option<BackgroundAgentStatus> {
    items.iter().rev().find_map(|item| match &item.kind {
        crate::app::TranscriptKind::BackgroundAgent(card) if card.agent_id == agent_id => {
            Some((**card).clone())
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn spawn_completed_failed_copy_and_render() {
        let payload = json!({
            "agent_id": "a-1",
            "subagent_type": "explore",
            "description": "map the codebase",
            "model": {"provider": "p", "model": "m", "effort": "high"},
            "background": true
        });
        let started = BackgroundAgentStatus::from_spawn_payload(&payload).unwrap();
        assert_eq!(started.headline, "explore agent started in background");
        assert!(started.detail.as_deref().unwrap().contains("m · high"));
        let done = BackgroundAgentStatus::completed_from(&started, &json!({}));
        assert_eq!(done.headline, "explore agent completed in background");
        let failed = BackgroundAgentStatus::failed_from(&started, &json!({"error": "boom"}));
        assert!(failed.detail.as_deref().unwrap().contains("boom"));
        let text: String = render_background_agent(&started, 100, &Palette::dark())
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            text.contains("explore agent started in background"),
            "{text}"
        );
    }
}
