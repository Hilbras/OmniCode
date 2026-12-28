//! Small App helpers kept out of `app.rs` for size (context estimate,
//! footer hints).

use ratatui::text::Line;

use crate::app::{App, TranscriptKind};
use crate::pages::PageAction;

impl App {
    /// Char-based context estimate (~4 chars/token) from the transcript, used
    /// when the provider omits usage (old engine `estimateTokensForMessages`
    /// fallback). Excludes the welcome/notice chrome.
    pub fn estimate_context_tokens(&self) -> u64 {
        let chars: usize = self
            .transcript
            .iter()
            .map(|item| match &item.kind {
                TranscriptKind::User
                | TranscriptKind::Assistant
                | TranscriptKind::Thinking
                | TranscriptKind::Tool(_) => item.text.len(),
                _ => 0,
            })
            .sum();
        (chars as u64).div_ceil(4)
    }

    /// Old footer transient hint: `Press Ctrl+C again to exit` for 2 s after
    /// an idle Ctrl+C.
    pub fn transient_hint(&self) -> Option<String> {
        if self.active_turn.is_some() || self.page.is_some() || self.pending_approval.is_some() {
            return None;
        }
        if self.last_ctrl_c.elapsed().as_secs_f64() < 2.0 {
            Some("Press Ctrl+C again to exit".to_string())
        } else {
            None
        }
    }

    /// Old footer ctrl+o hint: `expand` while collapsed details exist,
    /// `collapse` once expanded.
    pub fn expand_hint(&self) -> Option<&'static str> {
        let collapsible = self.transcript.iter().any(|item| match &item.kind {
            TranscriptKind::Thinking => item.text.lines().count() > 2,
            TranscriptKind::Tool(card) => {
                card.output.lines().filter(|l| !l.trim().is_empty()).count() > 3
            }
            TranscriptKind::ShellOutput { stdout, stderr, .. } => {
                stdout.lines().count() + stderr.lines().count() > 10
            }
            // Old `CompactionComponent.omitsExpandHint()`: the block carries its
            // own `(Ctrl-O to show compaction summary)` hint, so the footer
            // ctrl+o hint does not count it.
            _ => false,
        });
        if !collapsible {
            return None;
        }
        Some(if self.expand_thinking {
            "collapse"
        } else {
            "expand"
        })
    }

    /// Handle a bracketed paste. Old editor: `!...` pasted into an empty
    /// prompt enters bash mode and strips the leading `!`.
    pub fn handle_paste(&mut self, text: &str) -> bool {
        if self.page.is_some() || self.pending_approval.is_some() {
            return false;
        }
        if !self.state.shell_mode
            && self.draft.is_empty()
            && let Some(rest) = text.strip_prefix('!')
        {
            self.state.shell_mode = true;
            self.slash_matches.clear();
            self.completion_selected = 0;
            self.draft = rest.to_string();
            self.cursor = self.draft.len();
            return true;
        }
        if self.cursor >= self.draft.len() {
            self.draft.push_str(text);
        } else {
            self.draft.insert_str(self.cursor, text);
        }
        self.cursor = self.cursor.saturating_add(text.len());
        if !self.state.shell_mode {
            self.update_slash_matches();
        }
        true
    }

    /// Render the whole screen into ratatui lines.
    pub fn render_lines(&self, width: u16, height: u16) -> Vec<Line<'static>> {
        crate::render::render_lines(self, width, height)
    }

    /// Cursor (x, y) in the editor when no page is open.
    pub fn editor_cursor(&self, width: u16, height: u16) -> Option<(u16, u16)> {
        crate::render_cursor::editor_cursor(self, width, height)
    }

    pub(crate) fn apply_action(&mut self, action: PageAction) -> bool {
        match action {
            PageAction::Continue => true,
            PageAction::Close => {
                self.page = None;
                self.provider_scope = None;
                true
            }
            PageAction::Exit => {
                self.exit = true;
                false
            }
            PageAction::Trusted => {
                if let Err(err) = crate::trust_store::trust(&self.state.home, &self.state.work_dir)
                {
                    self.add_transcript(
                        TranscriptKind::Error,
                        format!("Failed to remember trust for this folder: {err}"),
                    );
                }
                self.state.trusted = true;
                self.page = None;
                if self.startup_resume.is_some() || self.startup_continue {
                    let resume = self.startup_resume.take();
                    let continue_last = std::mem::take(&mut self.startup_continue);
                    self.apply_startup_session(resume.as_deref(), continue_last);
                }
                true
            }
            PageAction::SwarmChoice {
                choice,
                task,
                start_was_on,
            } => {
                self.page = None;
                self.finish_swarm_choice(&choice, task, start_was_on);
                true
            }
            PageAction::GoalChoice {
                choice,
                objective,
                replace,
                raw_args,
            } => {
                self.page = None;
                self.finish_goal_choice(&choice, &objective, replace, &raw_args);
                true
            }
            PageAction::Notice(text) => {
                self.page = None;
                self.provider_scope = None;
                self.add_transcript(TranscriptKind::Notice, text);
                true
            }
            PageAction::Error(text) => {
                self.page = None;
                self.provider_scope = None;
                self.add_transcript(TranscriptKind::Error, text);
                true
            }
            PageAction::SessionSelect(id) => {
                self.continue_session(&id);
                true
            }
            PageAction::SessionDelete(id) => {
                self.delete_session_from_picker(&id);
                true
            }
        }
    }
}

impl App {
    /// Old `hasActiveAgentSwarmToolCall`: a live swarm panel whose tool call
    /// has not ended yet.
    pub fn has_active_swarm_tool_call(&self) -> bool {
        self.transcript.iter().any(|item| {
            matches!(
                &item.kind,
                TranscriptKind::SwarmPanel(panel) if panel.tool_active
            )
        })
    }

    /// True while any live swarm panel has running members or a terminal fill
    /// animation in flight (drives the 80 ms redraw tick).
    pub fn has_animated_swarms(&self, now_ms: u64) -> bool {
        self.transcript.iter().any(|item| {
            matches!(
                &item.kind,
                TranscriptKind::SwarmPanel(panel) if panel.has_animated_members(now_ms)
            )
        })
    }
}

impl App {
    /// True while the active turn has a running foreground subagent card
    /// (drives its braille spinner on the 80 ms frame tick).
    pub fn has_animated_subagents(&self) -> bool {
        self.active_turn.is_some()
            && self.transcript.iter().any(|item| {
                matches!(
                    &item.kind,
                    TranscriptKind::Subagent(card)
                        if card.status == crate::transcript::SubagentStatus::Running
                )
            })
    }
}
