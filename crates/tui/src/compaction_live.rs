//! Live compaction runs (old `isCompacting` + `CompactionComponent` lifecycle):
//! `/compact` and auto-compaction run on a worker thread; events stream into
//! the transcript; Esc/Ctrl+C cancels.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use omnicode_sdk::events::SdkEvent;

use crate::app::{App, TranscriptKind};
use crate::motion::ActivityMode;
use crate::transcript::{CompactionPhase, CompactionView};

/// One running compaction worker.
pub struct ActiveCompaction {
    pub rx: Receiver<CompactionMsg>,
    pub cancel: Arc<AtomicBool>,
    pub transcript_index: usize,
    pub instruction: Option<String>,
}

/// Messages from the compaction worker.
pub enum CompactionMsg {
    /// Durable event written to the wire log.
    Event(SdkEvent),
    /// Finished: Ok(()) or Err(message).
    Finished(Result<(), String>),
}

impl App {
    /// Whether a compaction is currently running (old `isCompacting`): a
    /// manual `/compact` worker or an auto-compaction block projected from
    /// `compaction_started`/`compaction_applied`.
    pub fn is_compacting(&self) -> bool {
        self.active_compaction.is_some() || self.auto_compaction_block.is_some()
    }

    /// Whether the TUI is busy (turn, shell or compaction): input queues.
    pub fn is_busy(&self) -> bool {
        self.active_turn.is_some()
            || self.active_shell.is_some()
            || self.active_compaction.is_some()
    }

    /// Start `/compact [instruction]` (old `handleCompactCommand` +
    /// `streamingUI.beginCompaction`). Refuses while a turn or shell runs.
    pub(crate) fn handle_compact_command(&mut self, args: &str) {
        if self.is_turn_active() {
            self.add_transcript(
                TranscriptKind::Notice,
                "Cannot /compact while streaming — press Esc or Ctrl-C first.",
            );
            return;
        }
        if self.is_compacting() {
            self.add_transcript(
                TranscriptKind::Notice,
                "Cannot /compact while compacting — wait for compaction to finish first.",
            );
            return;
        }
        let request = omnicode_sdk::compaction_modes::parse_compact_args(args);
        let handle = match self.with_session_handle() {
            Ok(handle) => handle,
            Err(message) => {
                self.add_transcript(TranscriptKind::Error, message);
                return;
            }
        };
        if request.preview {
            match handle.compact_preview(&request) {
                Ok(preview) => {
                    self.add_transcript(TranscriptKind::Info, preview.render());
                }
                Err(err) => {
                    self.add_transcript(
                        TranscriptKind::Error,
                        format!("Preview failed: {}", err.message),
                    );
                }
            }
            return;
        }
        self.start_compaction_run(handle, request, true);
    }

    /// Start a compaction worker: appends the running block and spawns the
    /// worker thread. `manual` marks a user `/compact` (auto runs don't show
    /// an instruction).
    pub(crate) fn start_compaction_run(
        &mut self,
        handle: omnicode_sdk::SessionHandle,
        request: omnicode_sdk::compaction_modes::CompactRequest,
        manual: bool,
    ) {
        let _ = manual;
        let instruction = request.display_instruction();
        let view = CompactionView::running(instruction.clone());
        let transcript_index = self.transcript.len();
        self.add_transcript(TranscriptKind::Compaction(view), String::new());
        let (tx, rx) = channel::<CompactionMsg>();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_handle = handle.clone();
        let worker_tx = tx;
        let worker_request = request;
        std::thread::spawn(move || {
            // The worker appends events directly through the handle; live
            // subscribers also receive them, so the TUI sees the lifecycle.
            let result = worker_handle
                .compact_request(&worker_request)
                .map(|_| ())
                .map_err(|e| e.message);
            let _ = worker_tx.send(CompactionMsg::Finished(result));
        });
        self.compaction_tip = Some(crate::motion::working_tip_for(self.now_ms));
        self.active_compaction = Some(ActiveCompaction {
            rx,
            cancel,
            transcript_index,
            instruction,
        });
        self.activity = ActivityMode::Hidden;
    }

    /// Cancel the running compaction (Esc/Ctrl+C): marks the block cancelled.
    pub fn cancel_compaction(&mut self) {
        let Some(active) = self.active_compaction.take() else {
            return;
        };
        active.cancel.store(true, Ordering::SeqCst);
        if let Some(item) = self.transcript.get_mut(active.transcript_index)
            && let TranscriptKind::Compaction(view) = &mut item.kind
        {
            *view = CompactionView::cancelled(active.instruction.clone());
        }
        self.activity = ActivityMode::Hidden;
        // Old `finishCompaction`: release one queued message when idle.
        self.drain_one_queued();
    }

    /// Drain compaction worker messages (called from `tick`). Returns true
    /// when a redraw is needed.
    pub(crate) fn tick_compaction(&mut self) -> bool {
        let mut redraw = false;
        loop {
            let msg = match self.active_compaction.as_ref() {
                Some(active) => match active.rx.try_recv() {
                    Ok(msg) => msg,
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.finish_compaction(None);
                        return true;
                    }
                },
                None => return redraw,
            };
            redraw = true;
            match msg {
                CompactionMsg::Event(_event) => {
                    // Lifecycle events are reflected through `project_event`
                    // (live subscriber) and the worker result; nothing extra.
                }
                CompactionMsg::Finished(result) => {
                    self.finish_compaction(Some(result));
                    return true;
                }
            }
        }
        redraw
    }

    /// Finish the compaction run: update the block from the durable
    /// `compaction_applied`/`compaction_cancelled` events.
    fn finish_compaction(&mut self, result: Option<Result<(), String>>) {
        let Some(active) = self.active_compaction.take() else {
            return;
        };
        let instruction = active.instruction.clone();
        let events = self
            .with_session_handle()
            .ok()
            .and_then(|h| h.events().ok())
            .unwrap_or_default();
        let applied = events.iter().rev().find(|e| e.kind == "compaction_applied");
        let cancelled = events
            .last()
            .is_some_and(|e| e.kind == "compaction_cancelled");
        let requested_only = events.last().is_some_and(|e| {
            e.kind == "note"
                && e.payload.get("compact_requested").and_then(|v| v.as_bool()) == Some(true)
        });
        let view = match (result, cancelled) {
            (Some(Err(message)), _) => {
                self.add_transcript(
                    TranscriptKind::Error,
                    format!("Compaction failed: {message}"),
                );
                CompactionView::cancelled(instruction)
            }
            (_, true) => CompactionView::cancelled(instruction),
            (_, false) => match applied {
                Some(event) => {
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
                    // The compaction shrank the context: update the meter.
                    self.state.context_tokens = after;
                    CompactionView::complete(instruction, summary, before, after)
                }
                None if requested_only => {
                    CompactionView::complete(instruction, String::new(), 0, 0)
                }
                None => CompactionView::cancelled(instruction),
            },
        };
        if let Some(item) = self.transcript.get_mut(active.transcript_index)
            && let TranscriptKind::Compaction(slot) = &mut item.kind
        {
            *slot = view;
        }
        self.activity = ActivityMode::Hidden;
        // Old `finishCompaction`: release one queued message when idle.
        self.drain_one_queued();
    }
}

/// Format a compaction block phase for tests/logs.
pub fn phase_label(phase: CompactionPhase) -> &'static str {
    match phase {
        CompactionPhase::Running => "running",
        CompactionPhase::Complete => "complete",
        CompactionPhase::Cancelled => "cancelled",
    }
}

/// A tiny sleep helper kept for the worker's retry pacing in tests.
pub fn retry_pause() {
    std::thread::sleep(Duration::from_millis(1));
}
