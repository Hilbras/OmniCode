//! Turn-end finalization: clear live state, todo cleanup and queued release.

use omnicode_sdk::approvals::{ApprovalDecision, ApprovalResponse};

use crate::app::{App, TranscriptKind};
use crate::motion::ActivityMode;

impl App {
    pub(crate) fn finish_turn(&mut self) {
        self.active_turn = None;
        if self.active_shell.is_none() {
            self.activity = ActivityMode::Hidden;
        }
        self.pending_approval = None;
        self.pending_loop_confirm = None;
        self.notify_panel.set_ended(true);
        if let Some(pending) = self.pending_question.take() {
            let _ = pending
                .tx
                .send(omnicode_sdk::approvals::QuestionAnswer::Dismissed);
        }
        // Old turn-end rule: a todo list whose items are all done disappears.
        self.maybe_clear_finished_todos();
        // Old `finalizeTurn`: release one queued message when idle.
        self.drain_one_queued();
    }

    /// Cancel the active turn (Ctrl+C / Esc while running).
    pub fn cancel_turn(&mut self) {
        let Some(turn) = self.active_turn.take() else {
            return;
        };
        // Unblock any pending approval with a denial before cancelling.
        let _ = turn.decision_tx.send(ApprovalResponse {
            decision: ApprovalDecision::Deny,
            reason: Some("cancelled by user".into()),
        });
        let _ = turn.handle.cancel();
        if let Some(pending) = self.pending_question.take() {
            let _ = pending
                .tx
                .send(omnicode_sdk::approvals::QuestionAnswer::Dismissed);
        }
        self.pending_approval = None;
        self.pending_loop_confirm = None;
        self.notify_panel.set_ended(true);
        self.activity = ActivityMode::Hidden;
        self.add_transcript(TranscriptKind::Notice, "Turn cancelled.");
        self.finish_swarm_task_entry();
        crate::swarm_panel_projection::cancel_active_swarms_live(&mut self.transcript);
        self.drain_one_queued();
    }
}
