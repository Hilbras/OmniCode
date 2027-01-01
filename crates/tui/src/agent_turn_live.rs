//! Background prompt turns: SDK loop on a worker; UI events via mpsc.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use omnicode_sdk::Harness;
use omnicode_sdk::approvals::{
    ApprovalRequest, ApprovalResponse, QuestionAnswer, QuestionHandler, QuestionRequest,
};
use omnicode_sdk::events::SdkEvent;
use omnicode_sdk::runtime::runtime_configured;

use crate::app::{App, TranscriptKind};
use crate::motion::ActivityMode;
use crate::pages::approval::PendingApproval;
use crate::pages::question::PendingQuestion;

pub enum TurnMsg {
    Event(SdkEvent),
    Ephemeral(SdkEvent),
    /// The worker is blocked awaiting a user approval decision; the reply
    /// sender routes the answer to this exact request.
    ApprovalRequest(ApprovalRequest, Sender<ApprovalResponse>),
    /// The worker is blocked waiting for an AskUserQuestion dialog answer.
    QuestionRequest(QuestionRequest, Sender<QuestionAnswer>),
    Finished(Result<usize, String>),
}

/// A running prompt turn.
pub struct ActiveTurn {
    pub rx: Receiver<TurnMsg>,
    pub handle: omnicode_sdk::SessionHandle,
    /// Streaming text/thinking accumulated for the current step.
    pub streaming_text: String,
    pub streaming_thinking: String,
    /// Transcript index of the thinking block collapsed at the first answer
    /// token; late thinking deltas append to it (old `flushThinkingToTranscript`).
    pub live_thinking_index: Option<usize>,
    /// Pending tool calls indexed by transcript position, awaiting results.
    pub pending_tools: std::collections::HashMap<String, usize>,
}

/// Start a prompt turn for the TUI (unconfigured homes keep the record-only path).
pub(crate) fn submit_prompt(app: &mut App, text: &str) -> bool {
    if app.active_turn.is_some() || app.active_shell.is_some() {
        app.enqueue(crate::queue::QueuedMessage::prompt(text));
        return true;
    }
    let options = app
        .state
        .harness_options()
        .with_plan_mode(app.state.plan_mode);
    let harness = match Harness::with_options(options) {
        Ok(h) => h,
        Err(err) => {
            app.add_transcript(TranscriptKind::Error, format!("Error: {}", err.message));
            return false;
        }
    };
    let handle = match ensure_session(app, &harness) {
        Ok(h) => h,
        Err(message) => {
            app.add_transcript(TranscriptKind::Error, format!("Error: {message}"));
            return false;
        }
    };
    let hidden = std::mem::take(&mut app.hidden_next_prompt);
    if !runtime_configured(&app.state.config, &app.state.home) {
        let payload = if hidden {
            serde_json::json!({ "text": text, "hidden": true })
        } else {
            serde_json::json!({ "text": text })
        };
        let _ = handle.append_event("prompt_submitted", payload);
        app.add_transcript(
            TranscriptKind::Notice,
            "No model configured. Run /provider to add one and set its API key.",
        );
        return false;
    }
    let model = if app.state.model_alias.is_empty() {
        None
    } else {
        Some(app.state.model_alias.clone())
    };
    handle.set_model_override(model);
    if hidden {
        handle.set_hidden_next_prompt(true);
    }

    // Old Updates panel clears at turn start; loop dialog is per-turn.
    app.notify_panel.clear();
    app.pending_loop_confirm = None;
    app.turn_number = app.turn_number.saturating_add(1);
    let (tx, rx) = channel::<TurnMsg>();

    // Live subscriber: every durable event + ephemeral delta arrives in order.
    let sub_tx = tx.clone();
    handle.on_event(move |ev| {
        let msg = if ev.seq == 0 {
            TurnMsg::Ephemeral(ev)
        } else {
            TurnMsg::Event(ev)
        };
        let _ = sub_tx.send(msg);
    });

    // Approval handler: notify the UI with a per-request reply channel and
    // block until that exact request is answered (concurrent requests never
    // share or overwrite one another's response slot).
    let approval_tx = tx.clone();
    let approval: omnicode_sdk::ApprovalHandler = Arc::new(move |req: ApprovalRequest| {
        let (reply_tx, reply_rx) = channel::<ApprovalResponse>();
        if approval_tx
            .send(TurnMsg::ApprovalRequest(req, reply_tx))
            .is_err()
        {
            return ApprovalResponse::deny("approval channel closed");
        }
        reply_rx
            .recv_timeout(Duration::from_secs(600))
            .unwrap_or_else(|_| ApprovalResponse::deny("approval timed out"))
    });
    handle.set_approval_handler(approval);

    // Question handler: notify the UI with a per-request reply channel.
    let question_send_tx = tx.clone();
    let question: QuestionHandler = Arc::new(move |req: QuestionRequest| {
        let (reply_tx, reply_rx) = channel::<QuestionAnswer>();
        if question_send_tx
            .send(TurnMsg::QuestionRequest(req, reply_tx))
            .is_err()
        {
            return QuestionAnswer::Dismissed;
        }
        reply_rx
            .recv_timeout(Duration::from_secs(600))
            .unwrap_or(QuestionAnswer::Dismissed)
    });
    handle.set_question_handler(question);

    let worker_handle = handle.clone();
    let worker_tx = tx;
    let prompt = text.to_string();
    std::thread::spawn(move || {
        let result = worker_handle
            .prompt(&prompt)
            .map(|turn| turn.events.len())
            .map_err(|e| e.message);
        let _ = worker_tx.send(TurnMsg::Finished(result));
    });

    app.turn_had_tool = false;
    app.last_final_text = None;
    app.active_turn = Some(ActiveTurn {
        rx,
        handle,
        streaming_text: String::new(),
        streaming_thinking: String::new(),
        live_thinking_index: None,
        pending_tools: std::collections::HashMap::new(),
    });
    app.activity = ActivityMode::Waiting;
    app.started_at = std::time::Instant::now();
    true
}

pub(crate) fn ensure_session(
    app: &mut App,
    harness: &Harness,
) -> Result<omnicode_sdk::SessionHandle, String> {
    if let Some(id) = &app.state.session_id
        && let Ok(handle) = harness.get_session(id)
    {
        return Ok(handle);
    }
    // Old default: "New Session" until the first prompt auto-titles it; the
    // session remembers its workspace directory for the /sessions picker.
    let work_dir = app.state.work_dir.display().to_string();
    let handle = harness
        .create_session_in("New Session", &work_dir)
        .map_err(|e| e.message)?;
    app.state.session_id = Some(handle.id());
    Ok(handle)
}

pub(crate) fn truncate_preview(text: &str, max: usize) -> String {
    let clean = text.trim().replace('\n', " ⏎ ");
    if clean.chars().count() <= max {
        return clean;
    }
    let cut: String = clean.chars().take(max).collect();
    format!("{cut}…")
}

impl App {
    /// Start a prompt turn from a method call site (`self.start_prompt_turn(text)`).
    pub(crate) fn start_prompt_turn(&mut self, text: &str) -> bool {
        submit_prompt(self, text)
    }

    /// Snapshot whether a turn is currently running.
    pub fn is_turn_active(&self) -> bool {
        self.active_turn.is_some()
    }

    /// Drain turn messages into UI state; true when a redraw is needed.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        let prev_now = self.now_ms;
        self.now_ms = now_ms;
        // Re-resolve an unknown window at most once per ~2 s (cache may land late).
        let mut redraw = false;
        if self.state.max_context_tokens == 0 && now_ms >= self.next_window_check_ms {
            self.next_window_check_ms = now_ms + 2_000;
            let before = self.state.max_context_tokens;
            self.state.refresh_context_window();
            if self.state.max_context_tokens != before {
                redraw = true;
            }
        }
        redraw = self.tick_shell() || redraw;
        redraw = self.tick_btw() || redraw;
        redraw = self.tick_compaction() || redraw;
        crate::hooks_live::tick_session_heartbeat(self, now_ms);
        if (self.has_animated_swarms(now_ms) || self.has_animated_subagents())
            && (now_ms / 80) != (prev_now / 80)
        {
            redraw = true;
        }
        let visible = self.activity.is_visible();
        let blink = crate::compaction_ui::BLINK_INTERVAL_MS;
        let mut redraw = redraw
            || if self.is_compacting() {
                // Old CompactionComponent: the running bullet blinks every 500 ms.
                (now_ms / blink) != (prev_now / blink)
            } else if visible {
                // Spinner frames advance at the style interval.
                self.activity.style().frame_at(now_ms) != self.activity.style().frame_at(prev_now)
            } else {
                // Footer tips rotate every 10 s even while idle.
                (now_ms / crate::motion::TIP_ROTATE_INTERVAL_MS)
                    != (prev_now / crate::motion::TIP_ROTATE_INTERVAL_MS)
            };
        loop {
            let msg = match self.active_turn.as_ref() {
                Some(turn) => match turn.rx.try_recv() {
                    Ok(msg) => msg,
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.finish_turn();
                        return true;
                    }
                },
                None => return redraw,
            };
            redraw = true;
            match msg {
                TurnMsg::Event(ev) => self.project_event(&ev),
                TurnMsg::Ephemeral(ev) => {
                    let delta = ev.payload.get("text").and_then(|v| v.as_str());
                    let thinking = ev.payload.get("thinking").and_then(|v| v.as_str());
                    match ev.kind.as_str() {
                        "child_event" => {
                            if !crate::mode_projection::project_child_notify(self, &ev.payload) {
                                crate::swarm_panel_projection::route_child_event_live(
                                    &mut self.transcript,
                                    &ev.payload,
                                    self.now_ms,
                                );
                            }
                        }
                        "tool_call_delta" => {
                            crate::swarm_panel_projection::project_tool_call_delta_live(
                                &mut self.transcript,
                                &ev.payload,
                            );
                            self.activity = ActivityMode::Tool;
                        }
                        "assistant_delta" => {
                            // Old guard: whitespace-only thinking deltas (e.g.
                            // encrypted reasoning) carry nothing to render and
                            // must not leave a spinner-less gap.
                            let thinking_visible =
                                thinking.map(|t| !t.trim().is_empty()).unwrap_or(false);
                            let has_draft = self
                                .active_turn
                                .as_ref()
                                .is_some_and(|t| !t.streaming_thinking.is_empty());
                            let text_visible = delta.is_some_and(|t| !t.is_empty());
                            if text_visible {
                                // First answer token: collapse the live thinking
                                // block into the transcript (old
                                // `flushThinkingToTranscript` before composing).
                                if let Some(turn) = self.active_turn.as_mut()
                                    && turn.live_thinking_index.is_none()
                                    && !turn.streaming_thinking.trim().is_empty()
                                {
                                    let done = std::mem::take(&mut turn.streaming_thinking);
                                    let idx = self.transcript.len();
                                    self.add_transcript(TranscriptKind::Thinking, done.trim());
                                    if let Some(turn) = self.active_turn.as_mut() {
                                        turn.live_thinking_index = Some(idx);
                                    }
                                }
                                self.activity = ActivityMode::Thinking;
                                if let Some(turn) = self.active_turn.as_mut()
                                    && let Some(t) = delta
                                {
                                    turn.streaming_text.push_str(t);
                                }
                            } else if let Some(t) = thinking
                                && (thinking_visible || has_draft)
                            {
                                self.activity = ActivityMode::Thinking;
                                // Providers such as NVIDIA interleave thinking
                                // deltas after the answer text started. They
                                // belong to the same thinking block, never a
                                // new stray `●` line.
                                let mut appended = false;
                                if let Some(turn) = self.active_turn.as_mut()
                                    && let Some(idx) = turn.live_thinking_index
                                {
                                    if let Some(item) = self.transcript.get_mut(idx) {
                                        item.text.push_str(t);
                                        appended = true;
                                    } else {
                                        turn.live_thinking_index = None;
                                    }
                                }
                                if !appended && let Some(turn) = self.active_turn.as_mut() {
                                    turn.streaming_thinking.push_str(t);
                                }
                            }
                        }
                        "turn_step" => {
                            self.activity = ActivityMode::Waiting;
                            if let Some(turn) = self.active_turn.as_mut() {
                                turn.streaming_text.clear();
                                turn.streaming_thinking.clear();
                                turn.live_thinking_index = None;
                            }
                        }
                        _ => {}
                    }
                }
                TurnMsg::ApprovalRequest(req, reply) => {
                    self.activity = ActivityMode::Waiting;
                    let pending = PendingApproval::with_reply(req, Some(reply));
                    if self.pending_approval.is_some() {
                        self.queued_approvals.push_back(pending);
                    } else {
                        self.pending_approval = Some(pending);
                    }
                }
                TurnMsg::QuestionRequest(req, reply) => {
                    self.activity = ActivityMode::Waiting;
                    let pending = PendingQuestion::new(req, reply);
                    if self.pending_question.is_some() {
                        self.queued_questions.push_back(pending);
                    } else {
                        self.pending_question = Some(pending);
                    }
                }
                TurnMsg::Finished(result) => {
                    let ok = result.is_ok();
                    if let Err(message) = result {
                        self.add_transcript(TranscriptKind::Error, format!("Error: {message}"));
                    }
                    // Old engine auto-exits a one-shot swarm on any TurnEnded
                    // (completed, failed, cancelled, or blocked).
                    self.finish_swarm_task_entry();
                    crate::swarm_panel_projection::cancel_active_swarms_live(&mut self.transcript);
                    self.finish_turn();
                    if ok && self.queued_messages.is_empty() {
                        self.continue_goal_after_turn();
                    }
                    return true;
                }
            }
        }
        redraw
    }
}
