//! Durable SDK event projection into the TUI transcript and live state.

use crate::agent_turn_live::truncate_preview;
use crate::app::{App, TranscriptKind};
use crate::markdown::{ToolCard, ToolStatus};
use crate::motion::ActivityMode;
use omnicode_sdk::events::SdkEvent;
impl App {
    pub(crate) fn project_event(&mut self, event: &SdkEvent) {
        match event.kind.as_str() {
            "assistant_message" => {
                let text = event
                    .payload
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let thinking = event
                    .payload
                    .get("thinking")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let flushed_index = self
                    .active_turn
                    .as_ref()
                    .and_then(|t| t.live_thinking_index);
                let mut live_thinking = String::new();
                if let Some(turn) = self.active_turn.as_mut() {
                    turn.streaming_text.clear();
                    live_thinking = std::mem::take(&mut turn.streaming_thinking);
                    turn.live_thinking_index = None;
                }
                // Last step prompt size fills the context window.
                if let Some(usage) = event.payload.get("usage") {
                    let prompt = usage
                        .get("input_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    let cache_read = usage
                        .get("cache_read_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    let output = usage
                        .get("output_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    if prompt > 0 || cache_read > 0 || output > 0 {
                        self.state.context_tokens = prompt + cache_read + output;
                    } else {
                        // Old engine estimate fallback: providers that omit usage
                        // still advance the meter via a char-based estimate.
                        self.state.context_tokens = self.estimate_context_tokens();
                    }
                    if self.state.max_context_tokens == 0 {
                        self.state.refresh_context_window();
                    }
                }
                if let Some(idx) = flushed_index {
                    // Replace the live thinking block with the durable text.
                    if !thinking.trim().is_empty()
                        && let Some(item) = self.transcript.get_mut(idx)
                    {
                        item.text = thinking.trim().to_string();
                    }
                } else if !thinking.trim().is_empty() {
                    self.add_transcript(TranscriptKind::Thinking, thinking);
                } else if !live_thinking.trim().is_empty() {
                    self.add_transcript(TranscriptKind::Thinking, live_thinking.trim());
                }
                if !text.trim().is_empty() {
                    self.last_final_text = Some(text.trim().to_string());
                    self.add_transcript(TranscriptKind::Assistant, text);
                }
            }
            "tool_call" => {
                self.activity = ActivityMode::Tool;
                self.turn_had_tool = true;
                if let Some(turn) = self.active_turn.as_mut() {
                    turn.streaming_text.clear();
                    turn.streaming_thinking.clear();
                    turn.live_thinking_index = None;
                }
                let calls: Vec<(String, String, String, serde_json::Value)> = event
                    .payload
                    .get("calls")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|c| {
                                let id = c.get("id")?.as_str()?.to_string();
                                let name = c.get("name")?.as_str()?.to_string();
                                let args_value = c
                                    .get("args")
                                    .cloned()
                                    .unwrap_or_else(|| serde_json::json!({}));
                                let args = args_value.to_string();
                                Some((id, name, args, args_value))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for (id, name, args, args_value) in calls {
                    if name == "AgentSwarm" {
                        crate::swarm_panel_projection::project_tool_call_live(
                            &mut self.transcript,
                            &id,
                            &args_value,
                        );
                        continue;
                    }
                    // Agent uses the dedicated subagent card.
                    if name == "Agent" {
                        continue;
                    }
                    if name == "ExitPlanMode" {
                        // Rendered as PlanBox once the approved plan result
                        // arrives (old ToolCallComponent.buildPlanPreview).
                        continue;
                    }
                    let idx = self.transcript.len();
                    self.add_tool_card(ToolCard {
                        name,
                        args,
                        output: String::new(),
                        is_error: false,
                        status: ToolStatus::Running,
                    });
                    if let Some(turn) = self.active_turn.as_mut() {
                        turn.pending_tools.insert(id, idx);
                    }
                }
            }
            "tool_result" => {
                self.activity = ActivityMode::Waiting;
                let name = event
                    .payload
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("tool");
                let call_id = event
                    .payload
                    .get("call_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let is_error = event
                    .payload
                    .get("is_error")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let output = event
                    .payload
                    .get("output")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if name == "AgentSwarm"
                    && crate::swarm_panel_projection::project_tool_result_live(
                        &mut self.transcript,
                        call_id,
                        output,
                        is_error,
                    )
                {
                    return;
                }
                if name == "Agent" {
                    // Success is already shown on the subagent card; surface a
                    // pre-spawn validation error as a compact error line.
                    if is_error {
                        let preview = truncate_preview(output, 400);
                        self.add_transcript(TranscriptKind::Error, format!("Agent: {preview}"));
                    }
                    return;
                }
                if name == "ExitPlanMode" {
                    crate::mode_projection::project_exit_plan_result(self, output, is_error);
                    return;
                }
                let idx = self.active_turn.as_mut().and_then(|t| {
                    t.pending_tools.remove(call_id).or_else(|| {
                        t.pending_tools.iter().find_map(|(_, idx)| {
                            match self.transcript.get(*idx).map(|item| &item.kind) {
                                Some(TranscriptKind::Tool(card)) if card.name == name => Some(*idx),
                                _ => None,
                            }
                        })
                    })
                });
                if let Some(idx) = idx
                    && let Some(item) = self.transcript.get_mut(idx)
                    && let TranscriptKind::Tool(card) = &mut item.kind
                {
                    card.output = output.to_string();
                    card.is_error = is_error;
                    card.status = if is_error {
                        ToolStatus::Error
                    } else {
                        ToolStatus::Ok
                    };
                } else if omnicode_sdk::todo::is_todo_tool(name) && !is_error {
                    // TodoPanel is authoritative; skip the body dump.
                } else {
                    let preview = truncate_preview(output, 400);
                    let kind = if is_error {
                        TranscriptKind::Error
                    } else {
                        TranscriptKind::Info
                    };
                    self.add_transcript(kind, format!("{name}: {preview}"));
                }
            }
            "goal_set" | "goal_updated" => self.project_goal_event(event),
            "todo_updated" => {
                let todos = omnicode_sdk::tools::builtins::todo::read_todo_items(
                    event
                        .payload
                        .get("todos")
                        .unwrap_or(&serde_json::Value::Null),
                );
                self.set_todos(todos);
            }
            "approval_decided" => {
                let decision = event
                    .payload
                    .get("decision")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if decision != "deny" {
                    self.add_transcript(TranscriptKind::Notice, format!("Approval: {decision}"));
                }
            }
            "prompt_steered" => {
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(|v| v.as_str())
                    .filter(|t| !t.trim().is_empty())
                {
                    self.add_transcript(TranscriptKind::User, text.to_string());
                }
            }
            "agent_spawned" | "agent_completed" | "agent_failed" => {
                if crate::background_agent_card::project_transcript(&mut self.transcript, event) {
                    return;
                }
                if !crate::swarm_panel_projection::project_agent_event_live(
                    &mut self.transcript,
                    event,
                ) {
                    crate::subagent_card::project_transcript(&mut self.transcript, event);
                }
            }
            "notify_user" => crate::mode_projection::project_notify_user(self, event),
            "reminder_injected" => crate::mode_projection::project_reminder_injected(self, event),
            "swarm_mode_enter" => {
                self.state.swarm_mode = true;
            }
            "swarm_mode_exit" => {
                self.state.swarm_mode = false;
            }
            "swarm_started" | "swarm_item" | "swarm_completed" => {
                crate::swarm_panel_projection::project_swarm_event_live(
                    &mut self.transcript,
                    event,
                );
            }
            "task_completed" => {
                crate::task_card::project_transcript(&mut self.transcript, event);
            }
            "cron_fired" | "cron_missed" | "cron.fired" | "cron.missed" => {
                crate::cron_card::project_transcript(&mut self.transcript, event);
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
                self.transcript.push(crate::app::TranscriptItem {
                    kind: TranscriptKind::SkillActivated { name, args },
                    text: String::new(),
                });
            }
            "compaction_started" => {
                // Auto-compaction (manual `/compact` drives its own block): add
                // a running block so the pre-turn compaction is visible.
                if self.active_compaction.is_none() && self.auto_compaction_block.is_none() {
                    let instruction = event
                        .payload
                        .get("instruction")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    let idx = self.transcript.len();
                    self.add_transcript(
                        TranscriptKind::Compaction(crate::transcript::CompactionView::running(
                            instruction,
                        )),
                        String::new(),
                    );
                    self.auto_compaction_block = Some(idx);
                }
            }
            "compaction_applied" => {
                if self.active_compaction.is_some() {
                    // Manual run: the worker updates its own block.
                    return;
                }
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
                self.state.context_tokens = after;
                let view =
                    crate::transcript::CompactionView::complete(None, summary, before, after);
                if let Some(idx) = self.auto_compaction_block.take()
                    && let Some(item) = self.transcript.get_mut(idx)
                {
                    item.kind = TranscriptKind::Compaction(view);
                } else {
                    self.add_transcript(TranscriptKind::Compaction(view), String::new());
                }
                self.compaction_tip = None;
            }
            "compaction_cancelled" => {
                if self.active_compaction.is_some() {
                    return;
                }
                if let Some(idx) = self.auto_compaction_block.take()
                    && let Some(item) = self.transcript.get_mut(idx)
                {
                    item.kind = TranscriptKind::Compaction(
                        crate::transcript::CompactionView::cancelled(None),
                    );
                }
                self.compaction_tip = None;
            }
            "note" => {
                if let Some(error) = event.payload.get("error").and_then(|v| v.as_str()) {
                    self.add_transcript(TranscriptKind::Error, format!("Error: {error}"));
                } else if event.payload.get("turn_outcome").and_then(|v| v.as_str())
                    == Some("cancelled")
                {
                    self.add_transcript(TranscriptKind::Notice, "Turn cancelled.");
                }
                if event.payload.get("plan_exited").and_then(|v| v.as_bool()) == Some(true) {
                    self.state.plan_mode = false;
                }
            }
            _ => {}
        }
    }
}

impl App {
    /// Test hooks: durable-event projection / ephemeral live event feed.
    #[doc(hidden)]
    pub fn project_event_for_test(&mut self, event: &SdkEvent) {
        self.project_event(event);
    }
    pub fn project_ephemeral_for_test(&mut self, event: &SdkEvent) {
        match event.kind.as_str() {
            "child_event" => {
                if !crate::mode_projection::project_child_notify(self, &event.payload) {
                    crate::swarm_panel_projection::route_child_event_live(
                        &mut self.transcript,
                        &event.payload,
                        self.now_ms,
                    );
                }
            }
            "tool_call_delta" => {
                crate::swarm_panel_projection::project_tool_call_delta_live(
                    &mut self.transcript,
                    &event.payload,
                );
            }
            _ => {}
        }
    }
}
