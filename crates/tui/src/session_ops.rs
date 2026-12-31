//! Session lifecycle used by the TUI: opening the `/sessions` picker,
//! continuing a session (with transcript replay), deleting sessions, `/title`
//! and `/fork`, and the startup `--resume` / `--continue` handoff.

use omnicode_sdk::Harness;
use omnicode_sdk::MAIN_AGENT;
use omnicode_sdk::events::{EventFilter, EventStream};
use omnicode_sdk::harness::HarnessOptions;

use crate::app::{App, TranscriptKind};
use crate::pages::Page;
use crate::pages::sessions::{self, SessionRow, SessionsPage};

const NO_ACTIVE_SESSION_MESSAGE: &str = "No active session. Send a message to start one.";
const MAX_TERMINAL_TITLE: usize = 200;

/// Resume command line for another process (`cd '<dir>' && omnicode --resume <id>`).
pub(crate) fn resume_command(work_dir: &str, id: &str) -> String {
    format!(
        "cd {} && omnicode --resume {}",
        quote_shell_arg(work_dir),
        quote_shell_arg(id)
    )
}

fn quote_shell_arg(arg: &str) -> String {
    let safe = !arg.is_empty()
        && arg.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':' | '@' | '+')
        });
    if safe {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

fn same_dir(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.trim_end_matches('/') == b.trim_end_matches('/'),
    }
}

impl App {
    /// Open the `/sessions` picker (old `showSessionPicker`).
    pub(crate) fn open_sessions_picker(&mut self) {
        if self.is_turn_active() {
            self.add_transcript(
                TranscriptKind::Notice,
                "Cannot switch sessions while streaming — press Esc or Ctrl-C first.",
            );
            return;
        }
        let rows = sessions::load_rows(&self.state);
        let current = self.state.session_id.clone().unwrap_or_default();
        let work_dir = self.state.work_dir.display().to_string();
        self.page = Some(Page::Sessions(SessionsPage::new(rows, current, work_dir)));
    }

    /// Continue a session from the picker (old `resumeSession` + replay).
    pub(crate) fn continue_session(&mut self, id: &str) {
        if self.is_turn_active() {
            self.add_transcript(
                TranscriptKind::Notice,
                "Cannot switch sessions while streaming — press Esc or Ctrl-C first.",
            );
            return;
        }
        if self.state.session_id.as_deref() == Some(id) {
            self.page = None;
            self.add_transcript(TranscriptKind::Notice, "Already on this session.");
            return;
        }
        let Some(store) = self.state.store() else {
            self.add_transcript(
                TranscriptKind::Error,
                format!("Failed to resume session {id}: session store unavailable"),
            );
            return;
        };
        let meta = match store.open_session(id) {
            Ok(meta) => meta,
            Err(err) => {
                self.page = None;
                self.add_transcript(
                    TranscriptKind::Error,
                    format!("Failed to resume session {id}: {err}"),
                );
                return;
            }
        };
        let current_dir = self.state.work_dir.display().to_string();
        if !meta.work_dir.is_empty() && !same_dir(&meta.work_dir, &current_dir) {
            self.page = None;
            self.add_transcript(
                TranscriptKind::Notice,
                format!(
                    "Current session is in a different working directory.\n  To resume, run: {}",
                    resume_command(&meta.work_dir, id)
                ),
            );
            return;
        }
        let records = match store.records(id, MAIN_AGENT) {
            Ok(records) => records,
            Err(err) => {
                self.page = None;
                self.add_transcript(
                    TranscriptKind::Error,
                    format!("Failed to resume session {id}: {err}"),
                );
                return;
            }
        };
        let events = EventStream::new(&records).after(0, &EventFilter::all());
        self.page = None;
        self.transcript.clear();
        self.clear_queue();
        self.scroll_to_bottom();
        self.state.session_id = Some(id.to_string());
        self.state.context_tokens = 0;
        self.apply_replayed_events(&events);
        self.add_transcript(TranscriptKind::Notice, format!("Resumed session ({id})."));
    }

    fn apply_replayed_events(&mut self, events: &[omnicode_sdk::events::SdkEvent]) {
        for (kind, text) in sessions::replay_events(events) {
            match kind {
                TranscriptKind::Tool(card) => self.add_tool_card(card),
                other => self.add_transcript(other, text),
            }
        }
        // Restore context usage and plan mode from the durable events.
        let mut plan_mode: Option<bool> = None;
        for event in events {
            match event.kind.as_str() {
                "assistant_message" => {
                    if let Some(usage) = event.payload.get("usage") {
                        let prompt = usage
                            .get("input_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let cache = usage
                            .get("cache_read_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let output = usage
                            .get("output_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        if prompt > 0 || cache > 0 || output > 0 {
                            self.state.context_tokens = prompt + cache + output;
                        }
                    }
                }
                "todo_updated" => {
                    let todos = omnicode_sdk::tools::builtins::todo::read_todo_items(
                        event
                            .payload
                            .get("todos")
                            .unwrap_or(&serde_json::Value::Null),
                    );
                    self.set_todos(todos);
                }
                "goal_set" | "goal_updated" => {
                    // Goal state hydrates from the durable goal events; replay
                    // does not repeat the lifecycle markers.
                    self.state.goal = omnicode_sdk::tools::goal::goal_from_payload(&event.payload);
                }
                "note" => {
                    if let Some(enabled) = event.payload.get("plan_mode").and_then(|v| v.as_bool())
                    {
                        plan_mode = Some(enabled);
                    }
                    if let Some(mode) = event
                        .payload
                        .get("permission_mode")
                        .and_then(|v| v.as_str())
                        && let Some(parsed) = omnicode_config::PermissionMode::parse(mode)
                    {
                        self.state.permission_mode = parsed;
                    }
                }
                "swarm_mode_enter" => {
                    self.state.swarm_mode = true;
                }
                "swarm_mode_exit" => {
                    self.state.swarm_mode = false;
                }
                _ => {}
            }
        }
        self.swarm_task_entry = false;
        // Hydrate the context meter from the latest compaction's tokens_after.
        for event in events.iter().rev() {
            if event.kind == "compaction_applied"
                && let Some(after) = event.payload.get("tokens_after").and_then(|v| v.as_u64())
            {
                self.state.context_tokens = after;
                break;
            }
        }
        self.maybe_clear_finished_todos();
        if let Some(enabled) = plan_mode {
            self.state.plan_mode = enabled;
        }
        if self.state.max_context_tokens == 0 {
            self.state.refresh_context_window();
        }
    }

    /// Delete a session from the picker (old `deleteSessionFromPicker`).
    pub(crate) fn delete_session_from_picker(&mut self, id: &str) {
        let was_current = self.state.session_id.as_deref() == Some(id);
        let result = match self.state.store() {
            Some(store) => store.delete(id).map_err(|e| e.to_string()),
            None => Err("session store unavailable".to_string()),
        };
        let rows = sessions::load_rows(&self.state);
        match result {
            Ok(()) => {
                if was_current {
                    self.state.session_id = None;
                    self.transcript.clear();
                    self.page = None;
                } else if let Some(Page::Sessions(page)) = &mut self.page {
                    page.finish_delete(id, true, rows);
                }
                self.add_transcript(TranscriptKind::Notice, "Session deleted.");
            }
            Err(message) => {
                if let Some(Page::Sessions(page)) = &mut self.page {
                    page.finish_delete(id, false, rows);
                }
                self.add_transcript(
                    TranscriptKind::Error,
                    format!("Failed to delete session {id}: {message}"),
                );
            }
        }
    }

    /// `/title [title]` (old `handleTitleCommand`).
    pub(crate) fn handle_title_command(&mut self, args: &str) {
        let title = args.trim();
        if title.is_empty() {
            let message = match &self.state.session_id {
                Some(id) => {
                    let meta = self.state.store().and_then(|s| s.open_session(id).ok());
                    match meta.map(|m| m.title).filter(|t| !t.trim().is_empty()) {
                        Some(current) => format!("Session title: {current}"),
                        None => format!("Session title: (not set) — id: {id}"),
                    }
                }
                None => "Session title: (not set)".to_string(),
            };
            self.add_transcript(TranscriptKind::Info, message);
            return;
        }
        let new_title: String = title.chars().take(MAX_TERMINAL_TITLE).collect();
        if let Err(message) = self.ensure_session_id() {
            self.add_transcript(
                TranscriptKind::Error,
                format!("Failed to set title: {message}"),
            );
            return;
        }
        let Some(id) = self.state.session_id.clone() else {
            return;
        };
        let result = match self.state.store() {
            Some(store) => store
                .set_custom_title(&id, &new_title)
                .map_err(|e| e.to_string()),
            None => Err("session store unavailable".to_string()),
        };
        match result {
            Ok(_) => self.add_transcript(
                TranscriptKind::Notice,
                format!("Session title set to: {new_title}"),
            ),
            Err(message) => self.add_transcript(
                TranscriptKind::Error,
                format!("Failed to set title: {message}"),
            ),
        }
    }

    /// `/fork` (old `handleForkCommand`): fork without switching.
    pub(crate) fn handle_fork_command(&mut self) {
        let Some(id) = self.state.session_id.clone() else {
            self.add_transcript(TranscriptKind::Error, NO_ACTIVE_SESSION_MESSAGE);
            return;
        };
        let Some(store) = self.state.store() else {
            self.add_transcript(
                TranscriptKind::Error,
                "Failed to fork session: session store unavailable",
            );
            return;
        };
        match store.fork(&id, None) {
            Ok(meta) => {
                let dir = self.state.work_dir.display().to_string();
                self.add_transcript(
                    TranscriptKind::Notice,
                    format!(
                        "Session forked ({}). Still in the original session; switch to the fork via /sessions.\n  To enter the fork in a new process, run: {}",
                        meta.id,
                        resume_command(&dir, &meta.id)
                    ),
                );
            }
            Err(err) => self.add_transcript(
                TranscriptKind::Error,
                format!("Failed to fork session: {err}"),
            ),
        }
    }

    fn ensure_session_id(&mut self) -> Result<String, String> {
        if let Some(id) = &self.state.session_id {
            return Ok(id.clone());
        }
        let options = HarnessOptions::new(&self.state.home)
            .with_cwd(&self.state.work_dir)
            .with_trusted(self.state.trusted);
        let harness = Harness::with_options(options).map_err(|e| e.message)?;
        let work_dir = self.state.work_dir.display().to_string();
        let handle = harness
            .create_session_in("New Session", &work_dir)
            .map_err(|e| e.message)?;
        if let Some(name) = &self.state.agent_profile {
            let _ = handle.bind_agent_profile(name, self.state.agent_file.as_deref());
        }
        let id = handle.id();
        self.state.session_id = Some(id.clone());
        Ok(id)
    }

    /// Record the startup `--resume` / `--continue` request and apply it
    /// immediately when the folder is already trusted (otherwise it waits for
    /// the trust gate).
    pub fn apply_startup(&mut self, resume: Option<String>, continue_last: bool) {
        self.startup_resume = resume;
        self.startup_continue = continue_last;
        if self.state.trusted && (self.startup_resume.is_some() || self.startup_continue) {
            let resume = self.startup_resume.take();
            let continue_last = std::mem::take(&mut self.startup_continue);
            self.apply_startup_session(resume.as_deref(), continue_last);
        }
    }

    /// Apply startup `--resume <id>` / bare `--resume` / `--continue` after the
    /// trust gate closes.
    pub(crate) fn apply_startup_session(&mut self, resume: Option<&str>, continue_last: bool) {
        if let Some(id) = resume {
            if id.is_empty() {
                self.open_sessions_picker();
            } else {
                self.continue_session(id);
            }
            return;
        }
        if continue_last {
            let current_dir = self.state.work_dir.display().to_string();
            // Store rows are already ordered most-recently-updated first; the
            // first matching row is the session to continue.
            let rows = sessions::load_rows(&self.state);
            let latest: Option<SessionRow> = rows
                .into_iter()
                .find(|r| r.work_dir.is_empty() || same_dir(&r.work_dir, &current_dir));
            match latest {
                Some(row) => self.continue_session(&row.id),
                None => self.add_transcript(
                    TranscriptKind::Notice,
                    format!(
                        "No sessions to continue under \"{current_dir}\"; starting a fresh session."
                    ),
                ),
            }
        }
    }
}
