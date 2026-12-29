//! Additional slash commands: `/usage`, `/compact`, `/undo`, `/btw`
//! (old `commands/{config,undo,btw}.ts` + `info.ts::showUsage`).

use omnicode_sdk::events::SdkEvent;

use crate::app::{App, TranscriptKind};
use crate::usage_panel::{usage_box, usage_report_lines_with_budgets};

impl App {
    /// Open the active session handle (same as modes::open_handle).
    pub(crate) fn with_session_handle(&mut self) -> Result<omnicode_sdk::SessionHandle, String> {
        crate::modes::open_handle(self)
    }

    /// `/usage` — session token usage, context window and session stats in the
    /// old `UsagePanelComponent` box.
    pub(crate) fn handle_usage_command(&mut self) {
        let (events, budgets) = match self.with_session_handle() {
            Ok(handle) => {
                let events = handle.events().unwrap_or_default();
                let budgets = omnicode_config::read_file(&handle.home().join("config.toml"))
                    .ok()
                    .flatten()
                    .map(|config| config.budgets.resolve())
                    .filter(|resolved| {
                        !resolved.session.is_empty()
                            || !resolved.agent.is_empty()
                            || resolved.pricing.is_some()
                    });
                (events, budgets)
            }
            Err(_) => (Vec::new(), None),
        };
        let lines = usage_report_lines_with_budgets(
            &events,
            &self.state.model_alias,
            self.state.context_tokens,
            self.state.max_context_tokens,
            budgets.as_ref(),
            &self.palette,
        );
        let width = 96usize;
        let boxed = usage_box(lines, " Usage ", width, &self.palette);
        self.add_transcript(
            TranscriptKind::Info,
            boxed
                .iter()
                .map(|l| {
                    l.spans
                        .iter()
                        .map(|s| s.content.clone())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }

    /// `/undo [count]` — withdraw the last prompt(s) from the session
    /// (old `handleUndoCommand`: records `session_undone` per prompt).
    pub(crate) fn handle_undo_command(&mut self, args: &str) {
        if self.is_turn_active() {
            self.add_transcript(
                TranscriptKind::Error,
                "Cannot undo while streaming — press Esc or Ctrl-C first.",
            );
            return;
        }
        let trimmed = args.trim();
        let count: usize = if trimmed.is_empty() {
            1
        } else if let Ok(n) = trimmed.parse::<usize>() {
            if n == 0 {
                self.add_transcript(
                    TranscriptKind::Error,
                    "Usage: /undo [count], where count is a positive integer.",
                );
                return;
            }
            n
        } else {
            self.add_transcript(
                TranscriptKind::Error,
                "Usage: /undo [count], where count is a positive integer.",
            );
            return;
        };
        let handle = match self.with_session_handle() {
            Ok(handle) => handle,
            Err(message) => {
                self.add_transcript(TranscriptKind::Error, message);
                return;
            }
        };
        // Count undoable prompts: user turns since the last undo/compaction.
        let events = handle.events().unwrap_or_default();
        let prompt_idx = undo_anchor_indices(&events);
        if prompt_idx.len() < count {
            if prompt_idx.is_empty() {
                let after_compaction = events.iter().any(|e| e.kind == "compaction_applied");
                self.add_transcript(
                    TranscriptKind::Notice,
                    if after_compaction {
                        "Nothing to undo after the last compaction."
                    } else {
                        "Nothing to undo."
                    },
                );
            } else {
                self.add_transcript(
                    TranscriptKind::Notice,
                    format!(
                        "Cannot undo {} prompt{}; only {} can be undone in the active context.",
                        count,
                        if count == 1 { "" } else { "s" },
                        prompt_idx.len()
                    ),
                );
            }
            return;
        }
        for _ in 0..count {
            if let Err(err) = handle.undo() {
                self.add_transcript(
                    TranscriptKind::Error,
                    format!("Failed to undo: {}", err.message),
                );
                return;
            }
        }
        // Remove the undone turns from the transcript locally.
        self.remove_last_undone_turns(count);
        // Refresh the todo panel from durable state (all-done lists clear).
        let events = handle.events().unwrap_or_default();
        let todos = omnicode_sdk::todo::items_from_events(&events);
        if todos
            .iter()
            .all(|t| t.status == omnicode_sdk::tools::builtins::todo::TodoStatus::Done)
        {
            self.clear_todos();
        } else {
            self.set_todos(todos);
        }
    }

    /// Drop the last `count` visible user turns (their User line onward) from
    /// the local transcript.
    fn remove_last_undone_turns(&mut self, count: usize) {
        for _ in 0..count {
            let Some(user_idx) = self
                .transcript
                .iter()
                .rposition(|item| item.kind == TranscriptKind::User)
            else {
                break;
            };
            self.transcript.truncate(user_idx);
        }
        self.scroll_to_bottom();
    }

    /// `/btw <question>` — answer a side question in a forked, read-only side
    /// conversation (old `handleBtwCommand`). Requires a configured model.
    pub(crate) fn handle_btw_command(&mut self, args: &str) {
        let prompt = args.trim();
        if prompt.is_empty() {
            self.add_transcript(
                TranscriptKind::Error,
                "Provide a question for /btw, e.g. `/btw why does the build fail?`.",
            );
            return;
        }
        if self.state.model_alias.trim().is_empty() {
            self.add_transcript(
                TranscriptKind::Error,
                "LLM not set, send \"/login\" to login",
            );
            return;
        }
        // Full streaming panel (old `BtwPanelComponent`): the worker streams
        // answer/thinking deltas into the panel above the editor.
        self.start_btw_question(prompt);
    }
}

/// Indices of undoable user prompts since the last undo/compaction.
fn undo_anchor_indices(events: &[SdkEvent]) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, event) in events.iter().enumerate() {
        match event.kind.as_str() {
            "prompt_submitted" => {
                if event.payload.get("hidden").and_then(|v| v.as_bool()) == Some(true) {
                    continue;
                }
                out.push(i);
            }
            "session_undone" | "compaction_applied" => out.clear(),
            _ => {}
        }
    }
    out
}
