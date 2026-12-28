//! `/memory` slash command handling (spec 0022c): list/show/confirm/forget/
//! export/pending/approve with the old CLI copy adapted to the v2 model.

use omnicode_sdk::memory_control::{self, MEMORY_DISABLED_MESSAGE};

use crate::app::{App, TranscriptKind};
use crate::pages::Page;
use crate::pages::memory::{
    MemoryPage, ParsedMemoryCommand, describe_scope, memory_row, parse_memory_command,
    record_lines, truncate_content,
};

impl App {
    pub(crate) fn handle_memory_command(&mut self, args: &str) {
        match parse_memory_command(args) {
            ParsedMemoryCommand::Error { message } => {
                self.add_transcript(TranscriptKind::Error, message);
            }
            ParsedMemoryCommand::List { scope, status } => {
                if !self.memory_enabled() {
                    self.add_transcript(TranscriptKind::Error, MEMORY_DISABLED_MESSAGE);
                    return;
                }
                self.open_memory_page(scope, status);
            }
            ParsedMemoryCommand::Show { id } => self.memory_show(&id),
            ParsedMemoryCommand::Confirm { id } => self.memory_confirm(&id),
            ParsedMemoryCommand::Forget { id, reason } => {
                self.memory_forget(&id, reason.as_deref())
            }
            ParsedMemoryCommand::Export { path } => self.memory_export(path.as_deref()),
            ParsedMemoryCommand::Pending => self.memory_pending(),
            ParsedMemoryCommand::Approve { id } => self.memory_approve(id.as_deref()),
        }
    }

    fn memory_enabled(&self) -> bool {
        memory_control::memory_enabled(&self.state.config, &self.state.home)
    }

    fn memory_disabled(&mut self) -> bool {
        if self.memory_enabled() {
            false
        } else {
            self.add_transcript(TranscriptKind::Error, MEMORY_DISABLED_MESSAGE);
            true
        }
    }

    fn open_memory_page(&mut self, scope: Option<String>, status: Option<String>) {
        match memory_control::list_memories(
            &self.state.config,
            &self.state.home,
            &self.state.work_dir,
            self.state.session_id.as_deref(),
            scope.as_deref(),
            status.as_deref(),
            None,
        ) {
            Ok(list) => {
                let rows = list.records.into_iter().map(memory_row).collect();
                self.page = Some(Page::Memory(Box::new(MemoryPage::new(rows, scope, status))));
            }
            Err(error) => self.add_transcript(TranscriptKind::Error, error.message),
        }
    }

    fn memory_show(&mut self, id: &str) {
        if self.memory_disabled() {
            return;
        }
        match memory_control::get_memory(
            &self.state.config,
            &self.state.home,
            &self.state.work_dir,
            self.state.session_id.as_deref(),
            id,
        ) {
            Ok(Some(record)) => {
                let mut lines = vec!["Memory".to_string()];
                lines.extend(record_lines(&record));
                self.add_transcript(TranscriptKind::Notice, lines.join("\n"));
            }
            Ok(None) => self.add_transcript(
                TranscriptKind::Error,
                memory_control::MEMORY_NOT_FOUND_MESSAGE,
            ),
            Err(error) => self.add_transcript(TranscriptKind::Error, error.message),
        }
    }

    fn memory_confirm(&mut self, id: &str) {
        if self.memory_disabled() {
            return;
        }
        let now = now_ms();
        match memory_control::confirm_memory(
            &self.state.config,
            &self.state.home,
            &self.state.work_dir,
            self.state.session_id.as_deref(),
            id,
            now,
        ) {
            Ok(memory_control::MemoryConfirmOutcome::Confirmed(record)) => {
                self.add_transcript(
                    TranscriptKind::Notice,
                    format!(
                        "Memory confirmed\n{}\n{}",
                        record.id,
                        truncate_content(&record.content, 70)
                    ),
                );
            }
            Ok(memory_control::MemoryConfirmOutcome::Unchanged(_, reason)) => {
                self.add_transcript(
                    TranscriptKind::Notice,
                    format!("Memory unchanged\n{reason}"),
                );
            }
            Ok(memory_control::MemoryConfirmOutcome::NotFound) => self.add_transcript(
                TranscriptKind::Error,
                memory_control::MEMORY_NOT_FOUND_MESSAGE,
            ),
            Ok(memory_control::MemoryConfirmOutcome::NotActive(_)) => self.add_transcript(
                TranscriptKind::Error,
                "Memory is not active. Run /memory list to see the current state.",
            ),
            Err(error) => self.add_transcript(
                TranscriptKind::Error,
                format!("Memory update failed: {}", error.message),
            ),
        }
    }

    fn memory_forget(&mut self, id: &str, reason: Option<&str>) {
        if self.memory_disabled() {
            return;
        }
        let now = now_ms();
        match memory_control::forget_memory(
            &self.state.config,
            &self.state.home,
            &self.state.work_dir,
            self.state.session_id.as_deref(),
            id,
            reason,
            now,
        ) {
            Ok(memory_control::MemoryForgetOutcome::Forgotten(record)) => {
                self.add_transcript(
                    TranscriptKind::Notice,
                    format!(
                        "Memory forgotten\n{}\n{}",
                        record.id,
                        truncate_content(&record.content, 70)
                    ),
                );
            }
            Ok(memory_control::MemoryForgetOutcome::NotFound) => self.add_transcript(
                TranscriptKind::Error,
                memory_control::MEMORY_NOT_FOUND_MESSAGE,
            ),
            Ok(memory_control::MemoryForgetOutcome::NotActive(_)) => self.add_transcript(
                TranscriptKind::Error,
                "Memory is not active. Run /memory list to see the current state.",
            ),
            Err(error) => self.add_transcript(
                TranscriptKind::Error,
                format!("Memory update failed: {}", error.message),
            ),
        }
    }

    fn memory_export(&mut self, path: Option<&str>) {
        if self.memory_disabled() {
            return;
        }
        let now = now_ms();
        match memory_control::export_memories(
            &self.state.config,
            &self.state.home,
            &self.state.work_dir,
            self.state.session_id.as_deref(),
            path,
            now,
        ) {
            Ok(outcome) => self.add_transcript(
                TranscriptKind::Notice,
                format!(
                    "Exported {} memories\n{}",
                    outcome.count,
                    outcome.path.display()
                ),
            ),
            Err(error) => self.add_transcript(
                TranscriptKind::Error,
                format!("Memory command failed: {}", error.message),
            ),
        }
    }

    fn memory_pending(&mut self) {
        if self.memory_disabled() {
            return;
        }
        match memory_control::pending_reviews(&self.state.config, &self.state.home) {
            Ok(items) if items.is_empty() => self.add_transcript(
                TranscriptKind::Notice,
                "No pending memory writes\nNothing is waiting for approval.",
            ),
            Ok(items) => {
                let mut lines = vec![format!("Pending memory writes ({})", items.len())];
                for item in items {
                    lines.push(format!(
                        "{}  {}  {}  {}  ({})",
                        item.id,
                        describe_scope(&item.draft.scope),
                        item.draft.provenance.as_str(),
                        truncate_content(&item.draft.content, 70),
                        item.reason
                    ));
                }
                self.add_transcript(TranscriptKind::Notice, lines.join("\n"));
            }
            Err(error) => self.add_transcript(TranscriptKind::Error, error.message),
        }
    }

    fn memory_approve(&mut self, id: Option<&str>) {
        if self.memory_disabled() {
            return;
        }
        let id = match id {
            Some(id) => id.to_string(),
            None => {
                let pending =
                    match memory_control::pending_reviews(&self.state.config, &self.state.home) {
                        Ok(items) => items,
                        Err(error) => {
                            self.add_transcript(TranscriptKind::Error, error.message);
                            return;
                        }
                    };
                match pending.len() {
                    0 => {
                        self.add_transcript(TranscriptKind::Error, "No pending memory writes.");
                        return;
                    }
                    1 => pending[0].id.clone(),
                    _ => {
                        self.add_transcript(
                            TranscriptKind::Error,
                            "Multiple pending memory writes; specify an id: /memory approve <id>",
                        );
                        return;
                    }
                }
            }
        };
        let now = now_ms();
        match memory_control::approve_review(
            &self.state.config,
            &self.state.home,
            &self.state.work_dir,
            self.state.session_id.as_deref(),
            &id,
            now,
        ) {
            Ok(record) => self.add_transcript(
                TranscriptKind::Notice,
                format!(
                    "Memory approved\n{}\n{}",
                    record.id,
                    truncate_content(&record.content, 70)
                ),
            ),
            Err(error) => self.add_transcript(
                TranscriptKind::Error,
                format!("Memory update failed: {}", error.message),
            ),
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
