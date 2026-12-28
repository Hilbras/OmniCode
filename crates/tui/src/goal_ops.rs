//! Goal command handlers and the autonomous-goal continuation loop (old
//! `commands/goal.ts` + `goalService.ts` turn-end driver).

use omnicode_config::PermissionMode;
use omnicode_sdk::SessionHandle;
use omnicode_sdk::goal_queue;

use crate::app::{App, TranscriptKind};
use crate::goal_cmd::{ParsedGoalCommand, parse_goal_command};
use crate::pages::Page;
use crate::pages::goal_start::GoalStartPage;

const LLM_NOT_SET_MESSAGE: &str = "LLM not set, send \"/login\" to login";
const RESUME_GOAL_INPUT: &str = "Resume the active goal.";

/// Apply a permission mode to the TUI state, config and live session (old
/// `setPermissionForGoal`). Returns false when the session write failed.
pub(crate) fn set_permission_for_goal(app: &mut App, mode: PermissionMode) -> bool {
    app.state.permission_mode = mode;
    app.state.save_config();
    if let Ok(handle) = crate::modes::open_handle(app) {
        let value = crate::pages::permission::mode_value(mode);
        if let Err(err) = handle.set_permission(&value) {
            app.add_transcript(TranscriptKind::Error, err.message);
            return false;
        }
    }
    true
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl App {
    /// `/goal [status|pause|resume|cancel|replace|next] | <objective>` (old
    /// `handleGoalCommand`).
    pub(crate) fn handle_goal_command(&mut self, args: &str) {
        match parse_goal_command(args) {
            ParsedGoalCommand::Error {
                message,
                hint,
                restore_input,
            } => {
                if hint {
                    self.add_transcript(TranscriptKind::Notice, message);
                } else {
                    self.add_transcript(TranscriptKind::Error, message);
                }
                if restore_input && self.draft.trim().is_empty() {
                    self.draft = format!("/goal {}", args.trim());
                    self.cursor = self.draft.len();
                }
            }
            ParsedGoalCommand::Status => self.show_goal_status(),
            ParsedGoalCommand::Pause => self.pause_goal_command(),
            ParsedGoalCommand::Resume => self.resume_goal_command(),
            ParsedGoalCommand::Cancel => self.cancel_goal_command(),
            ParsedGoalCommand::NextAdd { objective } => self.queue_next_goal(&objective),
            ParsedGoalCommand::NextManage => self.show_goal_queue(),
            ParsedGoalCommand::Create { objective, replace } => {
                self.create_goal_command(&objective, replace, args)
            }
        }
    }

    pub(crate) fn with_handle(&mut self) -> Result<SessionHandle, String> {
        crate::modes::open_handle(self)
    }

    fn show_goal_status(&mut self) {
        match self.state.goal.clone() {
            Some(goal) if goal.status.is_live() => {
                let snapshot = goal.snapshot(now_ms());
                self.add_transcript(TranscriptKind::GoalPanel(Box::new(snapshot)), "");
            }
            _ => self.add_transcript(
                TranscriptKind::Notice,
                "No goal set. Start one with `/goal <objective>`.",
            ),
        }
    }

    fn create_goal_command(&mut self, objective: &str, replace: bool, raw_args: &str) {
        if self.state.model_alias.trim().is_empty() {
            self.add_transcript(TranscriptKind::Error, LLM_NOT_SET_MESSAGE);
            return;
        }
        // Old: Always Ask / Ask When Needed show the start-permission prompt;
        // Never Ask starts directly.
        if matches!(
            self.state.permission_mode,
            PermissionMode::Manual | PermissionMode::Auto
        ) {
            self.page = Some(Page::GoalStart(GoalStartPage::new(
                objective.to_string(),
                replace,
                raw_args.trim().to_string(),
                self.state.permission_mode == PermissionMode::Auto,
            )));
            return;
        }
        self.start_goal(objective, replace);
    }

    /// Create the goal and submit the objective as a normal prompt (old
    /// `startGoal`). Returns true when the goal was created.
    pub(crate) fn start_goal(&mut self, objective: &str, replace: bool) -> bool {
        let handle = match self.with_handle() {
            Ok(handle) => handle,
            Err(message) => {
                self.add_transcript(TranscriptKind::Error, message);
                return false;
            }
        };
        match handle.create_goal(objective, None, replace) {
            Ok(state) => {
                self.state.goal = Some(state);
                self.add_transcript(TranscriptKind::GoalSet, "");
                self.submit_user_prompt(objective);
                true
            }
            Err(err) if err.code == "goal.already_exists" => {
                self.add_transcript(
                    TranscriptKind::Error,
                    "A goal is already active. Use `/goal replace <objective>` to replace it, or `/goal status` to inspect it.",
                );
                false
            }
            Err(err) => {
                self.add_transcript(TranscriptKind::Error, err.message);
                false
            }
        }
    }

    /// Finish the goal start permission prompt choice (old
    /// `startGoalWithPermission`).
    pub(crate) fn finish_goal_choice(
        &mut self,
        choice: &str,
        objective: &str,
        replace: bool,
        raw_args: &str,
    ) {
        if choice == "cancel" {
            self.draft = format!("/goal {raw_args}");
            self.cursor = self.draft.len();
            self.add_transcript(TranscriptKind::Notice, "Goal not started.");
            return;
        }
        let previous = self.state.permission_mode;
        let new_mode = match choice {
            "yolo" => Some(PermissionMode::Yolo),
            "auto" => Some(PermissionMode::Auto),
            "manual" => Some(PermissionMode::Manual),
            _ => None,
        };
        let switched = new_mode.is_some_and(|m| m != previous && m != PermissionMode::Manual);
        if let Some(mode) = new_mode
            && mode != previous
            && !set_permission_for_goal(self, mode)
        {
            return;
        }
        let started = self.start_goal(objective, replace);
        if !started && switched {
            set_permission_for_goal(self, previous);
            return;
        }
        if switched && let Some(mode) = new_mode {
            let (name, desc) = crate::state::permission_copy(mode);
            self.add_transcript(TranscriptKind::Notice, format!("Permission mode: {name}"));
            self.add_transcript(TranscriptKind::Notice, desc);
        }
    }

    fn pause_goal_command(&mut self) {
        let handle = match self.with_handle() {
            Ok(handle) => handle,
            Err(message) => {
                self.add_transcript(TranscriptKind::Error, message);
                return;
            }
        };
        match handle.pause_goal(None) {
            Ok(goal) => {
                if self.is_turn_active() {
                    self.cancel_turn();
                }
                self.state.goal = Some(goal);
                self.add_transcript(
                    TranscriptKind::Notice,
                    "Goal paused. Use `/goal resume` to continue.",
                );
            }
            Err(err) if err.code == "goal.not_found" => {
                self.add_transcript(TranscriptKind::Notice, "No goal to pause.");
            }
            Err(err) => self.add_transcript(TranscriptKind::Error, err.message),
        }
    }

    fn resume_goal_command(&mut self) {
        if self.state.model_alias.trim().is_empty() {
            self.add_transcript(TranscriptKind::Error, LLM_NOT_SET_MESSAGE);
            return;
        }
        let handle = match self.with_handle() {
            Ok(handle) => handle,
            Err(message) => {
                self.add_transcript(TranscriptKind::Error, message);
                return;
            }
        };
        match handle.resume_goal() {
            Ok(goal) => {
                self.state.goal = Some(goal);
                self.add_transcript(
                    TranscriptKind::GoalMarker {
                        headline: "Goal resumed by the user.".to_string(),
                        tone: crate::app::GoalTone::Primary,
                    },
                    "",
                );
                self.submit_user_prompt(RESUME_GOAL_INPUT);
            }
            Err(err) if err.code == "goal.not_found" => {
                self.add_transcript(TranscriptKind::Notice, "No goal to resume.");
            }
            Err(err) => self.add_transcript(TranscriptKind::Error, err.message),
        }
    }

    fn cancel_goal_command(&mut self) {
        let handle = match self.with_handle() {
            Ok(handle) => handle,
            Err(message) => {
                self.add_transcript(TranscriptKind::Error, message);
                return;
            }
        };
        match handle.cancel_goal() {
            Ok(Some(_)) => {
                if self.is_turn_active() {
                    self.cancel_turn();
                }
                self.state.goal = None;
                self.add_transcript(TranscriptKind::Notice, "Goal cancelled.");
            }
            Ok(None) => {
                self.add_transcript(TranscriptKind::Notice, "No goal to cancel.");
            }
            Err(err) => self.add_transcript(TranscriptKind::Error, err.message),
        }
    }

    fn queue_next_goal(&mut self, objective: &str) {
        let Some(session_id) = self.state.session_id.clone() else {
            self.add_transcript(TranscriptKind::Error, LLM_NOT_SET_MESSAGE);
            return;
        };
        let has_current = self.state.goal.as_ref().is_some_and(|g| g.status.is_live());
        if !has_current && !self.is_turn_active() {
            self.add_transcript(
                TranscriptKind::Notice,
                "No active goal. Starting this goal now.",
            );
            self.start_goal(objective, false);
            return;
        }
        match goal_queue::append_queue_item(&self.state.home, &session_id, objective) {
            Ok(_) => self.add_transcript(
                TranscriptKind::Notice,
                "Upcoming goal added. It will start after the current goal is complete.",
            ),
            Err(err) => self.add_transcript(TranscriptKind::Error, err.message),
        }
    }

    fn show_goal_queue(&mut self) {
        self.page = Some(Page::GoalQueue(
            crate::pages::goal_queue::GoalQueuePage::load(&self.state),
        ));
    }

    /// Promote the next queued goal after the current goal completed.
    pub(crate) fn promote_next_queued_goal(&mut self) {
        let Some(session_id) = self.state.session_id.clone() else {
            return;
        };
        let Ok(Some(next)) = goal_queue::pop_queue_front(&self.state.home, &session_id) else {
            return;
        };
        self.add_transcript(TranscriptKind::GoalSet, "");
        self.start_goal(&next.objective, false);
    }
}
