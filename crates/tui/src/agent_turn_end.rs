//! Turn-end finalization: clear live state, todo cleanup and queued release.

use omnicode_sdk::approvals::{ApprovalDecision, ApprovalResponse, QuestionAnswer};

use crate::app::{App, TranscriptKind};
use crate::motion::ActivityMode;
use crate::pages::approval::PendingApproval;
use crate::pages::question::PendingQuestion;

impl App {
    /// Deny the visible approval and every queued request so no worker waits.
    fn deny_pending_approvals(&mut self, reason: &str) {
        let deny = |pending: PendingApproval| {
            if let Some(tx) = pending.reply {
                let _ = tx.send(ApprovalResponse {
                    decision: ApprovalDecision::Deny,
                    reason: Some(reason.to_string()),
                });
            }
        };
        if let Some(pending) = self.pending_approval.take() {
            deny(pending);
        }
        while let Some(pending) = self.queued_approvals.pop_front() {
            deny(pending);
        }
    }

    /// Dismiss the visible question dialog and every queued dialog.
    fn dismiss_pending_questions(&mut self) {
        let dismiss = |pending: PendingQuestion| {
            let _ = pending.tx.send(QuestionAnswer::Dismissed);
        };
        if let Some(pending) = self.pending_question.take() {
            dismiss(pending);
        }
        while let Some(pending) = self.queued_questions.pop_front() {
            dismiss(pending);
        }
    }

    pub(crate) fn finish_turn(&mut self) {
        self.active_turn = None;
        if self.active_shell.is_none() {
            self.activity = ActivityMode::Hidden;
        }
        self.deny_pending_approvals("turn ended");
        self.pending_loop_confirm = None;
        self.notify_panel.set_ended(true);
        self.dismiss_pending_questions();
        // Old turn-end rule: a todo list whose items are all done disappears.
        self.maybe_clear_finished_todos();
        if self.terminal_active {
            crate::tui_prefs::bell_on_turn_end(&self.state.home);
        }
        // Old `finalizeTurn`: release one queued message when idle.
        self.drain_one_queued();
    }

    /// Cancel the active turn (Ctrl+C / Esc while running).
    pub fn cancel_turn(&mut self) {
        let Some(turn) = self.active_turn.take() else {
            return;
        };
        // Unblock any pending approval with a denial before cancelling.
        self.deny_pending_approvals("cancelled by user");
        let _ = turn.handle.cancel();
        self.dismiss_pending_questions();
        self.pending_loop_confirm = None;
        self.notify_panel.set_ended(true);
        self.activity = ActivityMode::Hidden;
        self.add_transcript(TranscriptKind::Notice, "Turn cancelled.");
        self.finish_swarm_task_entry();
        crate::swarm_panel_projection::cancel_active_swarms_live(&mut self.transcript);
        self.drain_one_queued();
    }
}
