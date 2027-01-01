//! TUI app state machine: transcript, editor, slash dispatch, pages, live turn.

use crate::agent_turn_live::ActiveTurn;
use crate::keys::{KeyCode, KeyEvent};
use crate::markdown::ToolCard;
use crate::motion::ActivityMode;
use crate::pages::Page;
use crate::pages::approval::PendingApproval;
use crate::pages::question::PendingQuestion;
use crate::pages::trust::TrustPage;
use crate::state::AppState;
use crate::theme::Palette;
use std::time::Instant;

pub use crate::shell_mode::{ShellMsg, ShellRun};
pub use crate::transcript::{GoalTone, TranscriptItem, TranscriptKind};

pub struct App {
    pub state: AppState,
    pub palette: Palette,
    pub transcript: Vec<TranscriptItem>,
    pub draft: String,
    pub cursor: usize,
    pub page: Option<Page>,
    pub exit: bool,
    pub last_ctrl_c: Instant,
    pub last_ctrl_d: Instant,
    /// Last idle Escape timestamp (`Esc Esc` opens the undo selector).
    pub last_escape: Option<Instant>,
    /// Draft undo snapshots (Ctrl--).
    pub draft_undo: Vec<(String, usize)>,
    /// Ctrl-G external editor request deferred to the terminal loop.
    pub pending_editor: Option<String>,
    /// True while `run_terminal` owns the real terminal.
    pub terminal_active: bool,
    pub show_help_hint: bool,
    /// Live slash completion results (the old TUI opens this immediately on `/`).
    pub slash_matches: Vec<crate::commands::Completion>,
    pub completion_selected: usize,
    /// Provider ids the currently open model picker was scoped to (from a
    /// `/provider` platform selection); cleared on close.
    pub provider_scope: Option<Vec<String>>,
    /// Running prompt turn (background thread + event channel).
    pub active_turn: Option<ActiveTurn>,
    /// Tool approval currently waiting for the user (plus queued requests).
    pub pending_approval: Option<PendingApproval>,
    pub queued_approvals: std::collections::VecDeque<PendingApproval>,
    /// Pending AskUserQuestion dialog (plus queued dialogs).
    pub pending_question: Option<PendingQuestion>,
    pub queued_questions: std::collections::VecDeque<PendingQuestion>,
    /// Activity-pane mode (waiting / thinking / tool / hidden).
    pub activity: ActivityMode,
    /// Wall-clock ms of the last animation tick.
    pub now_ms: u64,
    /// When the active turn started (elapsed badge).
    pub started_at: Instant,
    /// Ctrl+O toggles thinking preview expansion.
    pub expand_thinking: bool,
    /// Earliest wall-clock ms for the next context-window cache re-check.
    pub next_window_check_ms: u64,
    /// Swarm task was entered via `/swarm <task>`; it ends on any turn end
    /// (old engine `TurnEnded` auto-exit for the `task` trigger).
    pub swarm_task_entry: bool,
    /// Shell command running in the foreground from `!` mode.
    pub active_shell: Option<ShellRun>,
    /// Startup `--resume <id>` (`Some("")` = bare picker); applied after trust.
    pub startup_resume: Option<String>,
    /// Startup `--continue`: resume the most recent session for this workspace.
    pub startup_continue: bool,
    /// Transcript top line when scrolled away from the end (old `scrollTop`).
    pub scroll_top: std::cell::Cell<usize>,
    /// Whether the view follows the live end (old `followingEnd`; default on).
    pub scroll_follow_end: std::cell::Cell<bool>,
    /// Maximum top line at the last render (`content - viewport`, for paging).
    pub scroll_max: std::cell::Cell<usize>,
    /// Height of the transcript viewport at the last render (for paging keys).
    pub viewport_height: std::cell::Cell<usize>,
    /// Queued input while busy (old `queuedMessages`); drained one per turn.
    pub queued_messages: Vec<crate::queue::QueuedMessage>,
    /// Current todo list (old `TodoPanelComponent.getTodos` / `setTodos`).
    pub todos: Vec<omnicode_sdk::tools::builtins::todo::TodoItem>,
    /// Todo panel expanded via Ctrl+T (old `todoPanel.expanded`).
    pub todo_expanded: bool,
    /// Goal continuation tracking: idle-continuation streak + last final text.
    pub goal_no_progress_streak: usize,
    pub previous_idle_text: Option<String>,
    pub last_final_text: Option<String>,
    /// Whether the finishing turn ran a tool (resets the idle streak).
    pub turn_had_tool: bool,
    /// Next prompt is model-facing only (goal continuation): no User line,
    /// recorded as a hidden `prompt_submitted`.
    pub hidden_next_prompt: bool,
    /// Active compaction run (old `isCompacting` + `_activeCompactionBlock`):
    /// blocks input (queued), shows the `Compacting context…` block.
    pub active_compaction: Option<crate::compaction_live::ActiveCompaction>,
    /// Tip shown in the compacting block header (old `currentWorkingTip`).
    pub compaction_tip: Option<String>,
    /// Transcript index of an auto-compaction block projected from events.
    pub auto_compaction_block: Option<usize>,
    /// Mid-turn `NotifyUser` updates panel (old `NotifyPanelComponent`).
    pub notify_panel: crate::notify_panel::NotifyPanel,
    /// `/btw` side-question panel (old `BtwPanelComponent`).
    pub btw_panel: Option<crate::btw_panel::BtwPanel>,
    /// Loop-guard confirmation dialog (old `LoopConfirmationDialog`).
    pub pending_loop_confirm: Option<crate::loop_confirm::LoopConfirm>,
    /// 1-based prompt turn counter used by the loop dialog title.
    pub turn_number: u64,
    /// Next `SessionHeartbeat` hook tick (ms; 0 = unarmed).
    pub next_heartbeat_ms: u64,
}
impl App {
    pub fn new(state: AppState) -> Self {
        let palette = if state.theme == "light" {
            Palette::light()
        } else {
            Palette::dark()
        };
        let mut app = Self {
            state,
            palette,
            transcript: Vec::new(),
            draft: String::new(),
            cursor: 0,
            page: None,
            exit: false,
            last_ctrl_c: Instant::now() - std::time::Duration::from_secs(10),
            last_ctrl_d: Instant::now() - std::time::Duration::from_secs(10),
            last_escape: None,
            draft_undo: Vec::new(),
            pending_editor: None,
            terminal_active: false,
            show_help_hint: true,
            slash_matches: Vec::new(),
            completion_selected: 0,
            provider_scope: None,
            active_turn: None,
            pending_approval: None,
            queued_approvals: std::collections::VecDeque::new(),
            pending_question: None,
            queued_questions: std::collections::VecDeque::new(),
            activity: ActivityMode::Hidden,
            now_ms: 0,
            started_at: Instant::now(),
            expand_thinking: false,
            next_window_check_ms: 0,
            swarm_task_entry: false,
            active_shell: None,
            startup_resume: None,
            startup_continue: false,
            scroll_top: std::cell::Cell::new(0),
            scroll_follow_end: std::cell::Cell::new(true),
            scroll_max: std::cell::Cell::new(0),
            viewport_height: std::cell::Cell::new(1),
            queued_messages: Vec::new(),
            todos: Vec::new(),
            todo_expanded: false,
            goal_no_progress_streak: 0,
            previous_idle_text: None,
            last_final_text: None,
            turn_had_tool: false,
            hidden_next_prompt: false,
            active_compaction: None,
            compaction_tip: None,
            auto_compaction_block: None,
            notify_panel: crate::notify_panel::NotifyPanel::new(),
            btw_panel: None,
            pending_loop_confirm: None,
            turn_number: 0,
            next_heartbeat_ms: 0,
        };
        // Resolve the context window from the cached models.dev limits (the
        // interactive loop refreshes the cache in the background).
        app.state.refresh_context_window();
        // Apply `tui.toml` theme preference at startup (`dark`/`light`/`custom`).
        if let Ok(prefs) = crate::tui_prefs::load(&app.state.home)
            && let Some(theme) = prefs.theme.as_deref()
        {
            let _ = app.apply_theme_name(theme);
        }
        // First-run: trust gate (skipped once the folder is remembered).
        if !app.state.trusted {
            let disclosure = crate::trust_store::disclosure_sources(&app.state);
            app.page = Some(Page::Trust(
                TrustPage::new(app.state.work_dir.display().to_string())
                    .with_disclosure(disclosure),
            ));
        }
        app
    }

    pub fn add_transcript(&mut self, kind: TranscriptKind, text: impl Into<String>) {
        self.transcript.push(TranscriptItem {
            kind,
            text: text.into(),
        });
    }

    /// Record a structured tool card in the transcript.
    pub fn add_tool_card(&mut self, card: ToolCard) {
        self.transcript.push(TranscriptItem {
            kind: TranscriptKind::Tool(card),
            text: String::new(),
        });
    }

    /// Handle one key. Returns true when a redraw is needed.
    pub fn handle_key(&mut self, ev: &KeyEvent) -> bool {
        if ev.code != KeyCode::Escape {
            self.last_escape = None;
        }
        // A pending AskUserQuestion dialog takes all keys while shown (old
        // QuestionDialog: Esc/Ctrl+C dismiss, Ctrl+O toggles tool output).
        if self.pending_question.is_some() {
            if ev.is_ctrl('o') {
                self.expand_thinking = !self.expand_thinking;
                return true;
            }
            let Some(pending) = self.pending_question.as_mut() else {
                return true;
            };
            let key = pending.page.handle_key(ev);
            if let Some(answer) = pending.answer_for_key(&key) {
                let pending = self.pending_question.take();
                if let Some(pending) = pending {
                    let _ = pending.tx.send(answer);
                }
                self.pending_question = self.queued_questions.pop_front();
                self.activity = ActivityMode::Waiting;
            }
            return true;
        }
        if let Some(redraw) = self.handle_exit_keys(ev) {
            return redraw;
        }
        if ev.is_ctrl('o') && self.page.is_none() {
            self.expand_thinking = !self.expand_thinking;
            return true;
        }
        if let Some(redraw) = self.handle_todo_expand_key(ev) {
            return redraw;
        }
        if let Some(redraw) = self.handle_loop_confirm_key(ev) {
            return redraw;
        }
        // Shift+Tab toggles plan mode (old `onShiftTab`).
        if ev.code == KeyCode::BackTab && self.page.is_none() && self.pending_approval.is_none() {
            self.toggle_plan_mode();
            return true;
        }

        if let Some(pending) = self.pending_approval.as_mut() {
            if let Some(response) = crate::pages::approval::handle_approval_key(pending, ev) {
                self.resolve_pending_approval(response);
            }
            return true;
        }

        if let Some(page) = self.page.as_mut() {
            let action = page.handle_key(ev, &mut self.state);
            let redraw = self.apply_action(action);
            self.apply_provider_followup();
            return redraw;
        }

        if let Some(redraw) = self.handle_btw_notify_key(ev) {
            return redraw;
        }
        // Transcript scrolling keys (old alt-screen PageUp/PageDown/Home/End).
        if let Some(redraw) = self.handle_scroll_key(ev) {
            return redraw;
        }
        // Queue keys: Ctrl+S steers; ↑ on empty draft recalls last item.
        if let Some(redraw) = self.handle_queue_key(ev) {
            return redraw;
        }
        // Ctrl+B backgrounds a running `!` shell command (spec 0020b).
        if ev.is_ctrl('b') && self.active_shell.is_some() {
            return self.background_active_shell();
        }
        // Old bash mode: Backspace/Esc on an empty `!` prompt exits to prompt
        // mode (the `!` is not in the buffer).
        if self.state.shell_mode
            && self.draft.is_empty()
            && matches!(ev.code, KeyCode::Backspace | KeyCode::Escape)
        {
            self.state.shell_mode = false;
            return true;
        }
        if Self::is_newline_key(ev) {
            return self.handle_newline_key();
        }
        if ev.is_ctrl('-') {
            self.undo_draft();
            return true;
        }
        // Shell mode has no slash completion or slash commands.
        if !self.state.shell_mode
            && let Some(redraw) = self.handle_completion_key(ev)
        {
            return redraw;
        }
        if ev.is_ctrl('g') {
            return self.handle_editor_shortcut();
        }

        match ev.code {
            KeyCode::Escape => self.handle_escape_key(),
            KeyCode::Enter => self.handle_enter_key(),
            KeyCode::Backspace => self.backspace_draft(),
            KeyCode::Delete => self.delete_draft(),
            KeyCode::Left => {
                self.cursor = self.cursor.saturating_sub(1);
                true
            }
            KeyCode::Right => {
                if self.cursor < self.draft.len() {
                    self.cursor += 1;
                }
                true
            }
            KeyCode::Home => {
                self.cursor = 0;
                true
            }
            KeyCode::End => {
                self.cursor = self.draft.len();
                true
            }
            KeyCode::Char(c) if !ev.ctrl && !ev.alt => {
                // Leading `!` enters bash mode without inserting the `!`.
                if c == '!' && !self.state.shell_mode && self.draft.is_empty() {
                    self.state.shell_mode = true;
                    self.slash_matches.clear();
                    return true;
                }
                self.insert_draft_char(c);
                true
            }
            _ => false,
        }
    }
}
