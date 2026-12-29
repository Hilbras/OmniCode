//! SessionHandle file-history surface (spec 0023a): status, turns, diff,
//! feature-gated restore and optional history export.

use omnicode_history::{
    HistoryStatus, HistoryStore, MAX_DIFF_CHARS, RestoreReport, TurnRecord, restore_turn, turn_diff,
};

use crate::errors::{SdkError, SdkResult};
use crate::session::SessionHandle;

fn history_error(error: omnicode_history::HistoryError) -> SdkError {
    SdkError::runtime(error.to_string())
}

impl SessionHandle {
    /// File-history store for this session.
    pub fn history_store(&self) -> HistoryStore {
        HistoryStore::for_session(self.home(), &self.id())
    }

    /// Recorded file-history turns in chronological order.
    pub fn history_turns(&self) -> SdkResult<Vec<TurnRecord>> {
        self.history_store().read_turns().map_err(history_error)
    }

    /// History store statistics.
    pub fn history_status(&self) -> SdkResult<HistoryStatus> {
        self.history_store().status().map_err(history_error)
    }

    /// Bounded diff for one turn (defaults to the latest recorded turn).
    pub fn history_diff(&self, turn: Option<u64>, max_chars: Option<usize>) -> SdkResult<String> {
        let store = self.history_store();
        let turn_seq = match turn {
            Some(turn) => turn,
            None => store
                .latest_turn()
                .map_err(history_error)?
                .map(|record| record.turn_seq)
                .ok_or_else(|| SdkError::runtime("no file-history turns are recorded"))?,
        };
        turn_diff(&store, turn_seq, max_chars.unwrap_or(MAX_DIFF_CHARS)).map_err(history_error)
    }

    /// Restore files to their state at the start of `turn` (defaults to the
    /// latest turn). Gated by `[experimental] file_restore`; drift refuses
    /// without `force`.
    pub fn restore_files(
        &self,
        turn: Option<u64>,
        paths: Option<Vec<String>>,
        force: bool,
    ) -> SdkResult<RestoreReport> {
        let config = omnicode_config::read_file(&self.home().join("config.toml"))
            .map_err(|error| SdkError::config(error.to_string()))?
            .unwrap_or_default();
        if !config.experimental.resolve_file_restore() {
            return Err(SdkError::config(
                crate::history_runtime::FILE_RESTORE_DISABLED,
            ));
        }
        let store = self.history_store();
        let report = restore_turn(&store, turn, paths.as_deref(), force, &self.options.cwd)
            .map_err(history_error)?;
        crate::history_runtime::record_restored_event(self, &report);
        Ok(report)
    }

    /// Export the session, optionally including file-history records and
    /// referenced snapshot blobs.
    pub fn export_with_history(&self, include_history: bool) -> SdkResult<serde_json::Value> {
        let id = self.id();
        self.with_store(|store| {
            store
                .export_with_history(&id, include_history)
                .map_err(SdkError::from)
        })
    }
}
