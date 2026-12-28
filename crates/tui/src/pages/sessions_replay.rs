//! Replay a session's durable events back into transcript items (old resume
//! hydration): user prompts, thinking/assistant text and tool cards with their
//! results paired by call id.

use omnicode_sdk::events::SdkEvent;

use crate::app::TranscriptKind;
use crate::markdown::{ToolCard, ToolStatus};

/// Convert durable events into transcript items in arrival order.
pub(crate) fn replay_events(events: &[SdkEvent]) -> Vec<(TranscriptKind, String)> {
    let mut out: Vec<(TranscriptKind, String)> = Vec::new();
    let mut cards: Vec<(String, String, usize)> = Vec::new();
    let mut last_compaction_instruction: Option<String> = None;
    for event in events {
        match event.kind.as_str() {
            "prompt_submitted" => {
                if event.payload.get("hidden").and_then(|v| v.as_bool()) == Some(true) {
                    continue;
                }
                // Synthetic task notifications are rendered as completion cards;
                // cron/automation injected prompts are internal (the cron card is
                // projected from `cron_fired`; raw envelopes never leak).
                if event.payload.get("synthetic").and_then(|v| v.as_bool()) == Some(true)
                    && let Some("task" | "cron" | "automation") =
                        event.payload.get("source").and_then(|v| v.as_str())
                {
                    continue;
                }
                if let Some(card) = crate::cron_card::CronCard::from_prompt_origin(event) {
                    out.push((TranscriptKind::Cron(card), String::new()));
                    continue;
                }
                if let Some(text) = event.payload.get("text").and_then(|v| v.as_str())
                    && !text.is_empty()
                {
                    out.push((TranscriptKind::User, text.to_string()));
                }
            }
            "prompt_steered" => {
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(|v| v.as_str())
                    .filter(|t| !t.trim().is_empty())
                {
                    out.push((TranscriptKind::User, text.to_string()));
                }
            }
            "assistant_message" => {
                if let Some(thinking) = event
                    .payload
                    .get("thinking")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    out.push((TranscriptKind::Thinking, thinking.trim().to_string()));
                }
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    out.push((TranscriptKind::Assistant, text.to_string()));
                }
            }
            "tool_call" => {
                if let Some(calls) = event.payload.get("calls").and_then(|v| v.as_array()) {
                    for call in calls {
                        let id = call
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let name = call
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        let args_value = call
                            .get("args")
                            .cloned()
                            .unwrap_or_else(|| serde_json::json!({}));
                        if name == "AgentSwarm" {
                            crate::swarm_panel_projection::project_tool_call_replay(
                                &mut out,
                                &id,
                                &args_value,
                            );
                            continue;
                        }
                        if name == "Agent" || name == "ExitPlanMode" {
                            continue;
                        }
                        let args = args_value.to_string();
                        let idx = out.len();
                        out.push((
                            TranscriptKind::Tool(ToolCard {
                                name: name.clone(),
                                args,
                                output: String::new(),
                                is_error: false,
                                status: ToolStatus::Running,
                            }),
                            String::new(),
                        ));
                        cards.push((id, name, idx));
                    }
                }
            }
            "tool_result" => {
                let call_id = event
                    .payload
                    .get("call_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let name = event
                    .payload
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let output = event
                    .payload
                    .get("output")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let is_error = event
                    .payload
                    .get("is_error")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if name == "AgentSwarm"
                    && crate::swarm_panel_projection::project_tool_result_replay(
                        &mut out, call_id, output, is_error,
                    )
                {
                    continue;
                }
                if name == "Agent" {
                    if is_error {
                        out.push((
                            TranscriptKind::Error,
                            format!(
                                "Agent: {}",
                                crate::agent_turn_live::truncate_preview(output, 400)
                            ),
                        ));
                    }
                    continue;
                }
                if name == "ExitPlanMode" {
                    if !is_error {
                        if let Some(plan) = crate::plan_box::parse_exit_plan_output(output) {
                            out.push((TranscriptKind::PlanBox(Box::new(plan)), String::new()));
                        }
                    } else {
                        out.push((
                            TranscriptKind::Error,
                            format!(
                                "ExitPlanMode: {}",
                                crate::agent_turn_live::truncate_preview(output, 400)
                            ),
                        ));
                    }
                    continue;
                }
                let found = cards
                    .iter()
                    .rev()
                    .find(|(id, n, _)| {
                        (!call_id.is_empty() && id == call_id) || (call_id.is_empty() && n == name)
                    })
                    .map(|(_, _, idx)| *idx);
                if let Some(idx) = found
                    && let Some((TranscriptKind::Tool(card), _)) = out.get_mut(idx)
                {
                    card.output = output.to_string();
                    card.is_error = is_error;
                    card.status = if is_error {
                        ToolStatus::Error
                    } else {
                        ToolStatus::Ok
                    };
                }
            }
            "compaction_started" => {
                last_compaction_instruction = event
                    .payload
                    .get("instruction")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
            }
            "compaction_applied" => {
                let summary = event
                    .payload
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let before = event
                    .payload
                    .get("tokens_before")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let after = event
                    .payload
                    .get("tokens_after")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let instruction = event
                    .payload
                    .get("instruction")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                out.push((
                    TranscriptKind::Compaction(crate::transcript::CompactionView::complete(
                        instruction,
                        summary,
                        before,
                        after,
                    )),
                    String::new(),
                ));
                last_compaction_instruction = None;
            }
            "compaction_cancelled" => {
                // The instruction lives on the preceding `compaction_started`.
                let instruction = last_compaction_instruction;
                out.push((
                    TranscriptKind::Compaction(crate::transcript::CompactionView::cancelled(
                        instruction,
                    )),
                    String::new(),
                ));
                last_compaction_instruction = None;
            }
            "agent_spawned" | "agent_completed" | "agent_failed" => {
                if crate::background_agent_card::project_replay(&mut out, event) {
                    continue;
                }
                if !crate::swarm_panel_projection::project_agent_event_replay(&mut out, event) {
                    crate::subagent_card::project_replay(&mut out, event);
                }
            }
            "swarm_started" | "swarm_item" | "swarm_completed" => {
                crate::swarm_panel_projection::project_swarm_event_replay(&mut out, event);
            }
            "task_completed" => {
                crate::task_card::project_replay(&mut out, event);
            }
            "cron_fired" | "cron_missed" | "cron.fired" | "cron.missed" => {
                crate::cron_card::project_replay(&mut out, event);
            }
            "skill_activated" => {
                let name = event
                    .payload
                    .get("skill_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("skill")
                    .to_string();
                let args = event
                    .payload
                    .get("skill_args")
                    .and_then(|v| v.as_str())
                    .filter(|a| !a.trim().is_empty())
                    .map(str::to_string);
                out.push((TranscriptKind::SkillActivated { name, args }, String::new()));
            }
            _ => {}
        }
    }
    out
}

/// Test hook: replay durable events into transcript items.
#[doc(hidden)]
pub fn replay_for_test(events: &[SdkEvent]) -> Vec<(TranscriptKind, String)> {
    replay_events(events)
}
