//! `/add-dir` and `/restore` TUI commands (spec 0023a).

use crate::app::{App, TranscriptKind};
use crate::pages::Page;
use crate::pages::restore::RestorePage;

impl App {
    /// `/add-dir [path|list]`: list or remember an additional workspace
    /// directory in `.omnicode/local.toml` (`[workspace] additional_dirs`).
    pub(crate) fn handle_add_dir_command(&mut self, args: &str) {
        let trimmed = args.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("list") {
            let dirs = match omnicode_sdk::workspace::local_dirs(&self.state.work_dir) {
                Ok(dirs) => dirs,
                Err(error) => {
                    self.add_transcript(
                        TranscriptKind::Error,
                        format!("Cannot read workspace directories: {}", error.message),
                    );
                    return;
                }
            };
            if dirs.is_empty() {
                self.add_transcript(
                    TranscriptKind::Info,
                    "No additional workspace directories. Add one with /add-dir <path>.",
                );
            } else {
                let lines: Vec<String> = dirs.iter().map(|dir| format!("  {dir}")).collect();
                self.add_transcript(
                    TranscriptKind::Info,
                    format!("Additional workspace directories:\n{}", lines.join("\n")),
                );
            }
            return;
        }
        match omnicode_sdk::workspace::add_dir(&self.state.work_dir, trimmed) {
            Ok(dirs) => self.add_transcript(
                TranscriptKind::Notice,
                format!(
                    "Added workspace directory: {}\nAdditional directories: {}",
                    trimmed,
                    if dirs.is_empty() {
                        "(none)".to_string()
                    } else {
                        dirs.join(", ")
                    }
                ),
            ),
            Err(error) => self.add_transcript(
                TranscriptKind::Error,
                format!("Cannot add directory: {}", error.message),
            ),
        }
    }

    /// `/restore [turn] [--force]`: restore files from a history turn.
    pub(crate) fn handle_restore_command(&mut self, args: &str) {
        if self.is_turn_active() {
            self.add_transcript(
                TranscriptKind::Error,
                "Cannot restore while streaming — press Esc or Ctrl-C first.",
            );
            return;
        }
        if !self.state.config.experimental.resolve_file_restore() {
            self.add_transcript(
                TranscriptKind::Error,
                format!(
                    "Restore is disabled. {}",
                    omnicode_sdk::history_runtime::FILE_RESTORE_DISABLED
                ),
            );
            return;
        }
        let parsed = match omnicode_sdk::history::parse_restore_args(args) {
            Ok(parsed) => parsed,
            Err(error) => {
                self.add_transcript(TranscriptKind::Error, error);
                return;
            }
        };
        if parsed.turn.is_none() && !parsed.force {
            match RestorePage::load(&self.state) {
                Ok(Some(page)) => self.page = Some(Page::Restore(page)),
                Ok(None) => {
                    self.add_transcript(TranscriptKind::Info, "No recorded turns to restore.")
                }
                Err(error) => self.add_transcript(TranscriptKind::Error, error),
            }
            return;
        }
        let handle = match self.with_session_handle() {
            Ok(handle) => handle,
            Err(message) => {
                self.add_transcript(TranscriptKind::Error, message);
                return;
            }
        };
        match handle.restore_files(parsed.turn, None, parsed.force) {
            Ok(report) => self.add_transcript(TranscriptKind::Notice, report.render()),
            Err(error) => self.add_transcript(
                TranscriptKind::Error,
                format!("Restore failed: {}", error.message),
            ),
        }
    }
}
