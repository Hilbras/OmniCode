//! SDK history wiring (spec 0023a): per-turn snapshot recorder port, durable
//! file-history events and feature-gated restore.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use omnicode_config::Config;
use omnicode_history::{HistoryStore, RestoreReport, TurnRecorder, restore_turn};
use omnicode_tools::HistoryPort;
use serde_json::{Value, json};

use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Refusal copy when `[experimental] file_restore` is disabled.
pub const FILE_RESTORE_DISABLED: &str = "RestoreFile is disabled. Enable the experimental file_restore flag (OMNICODE_EXPERIMENTAL_FILE_RESTORE=1) to use it.";

/// History port handed to tools for one turn.
struct SessionHistoryPort {
    recorder: Arc<TurnRecorder>,
    store: HistoryStore,
    handle: SessionHandle,
    cwd: PathBuf,
    file_restore_enabled: bool,
}

impl HistoryPort for SessionHistoryPort {
    fn before_write(&self, path: &str) -> Result<(), String> {
        self.recorder
            .before_write(path)
            .map_err(|error| error.to_string())
    }

    fn restore(
        &self,
        turn: Option<u64>,
        paths: Option<Vec<String>>,
        force: bool,
    ) -> Result<String, String> {
        if !self.file_restore_enabled {
            return Err(FILE_RESTORE_DISABLED.to_string());
        }
        let report = restore_turn(&self.store, turn, paths.as_deref(), force, &self.cwd)
            .map_err(|error| error.to_string())?;
        record_restored_event(&self.handle, &report);
        Ok(report.render())
    }
}

/// Append a durable `file_restored` event for a restore report.
pub(crate) fn record_restored_event(handle: &SessionHandle, report: &RestoreReport) {
    let files: Vec<Value> = report
        .files
        .iter()
        .map(|file| {
            let outcome = match file.outcome {
                omnicode_history::RestoreOutcome::Restored => "restored",
                omnicode_history::RestoreOutcome::Deleted => "deleted",
            };
            json!({ "path": file.path, "outcome": outcome })
        })
        .collect();
    let _ = handle.append_event(
        "file_restored",
        json!({ "turn_seq": report.turn_seq, "files": files }),
    );
}

fn turn_seq_for(agent_config: &omnicode_agent::AgentConfig, handle: &SessionHandle) -> u64 {
    agent_config
        .extra_facts
        .get("turn_id")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| {
            handle
                .events()
                .map(|events| {
                    events
                        .iter()
                        .filter(|event| event.kind == "prompt_submitted")
                        .count() as u64
                })
                .unwrap_or(0)
        })
}

/// Attach the per-turn history recorder to `agent_config`, expose it to tools
/// through `history_port`, and gate `RestoreFile` via `file_restore_enabled`.
pub(crate) fn begin_turn(
    agent_config: &mut omnicode_agent::AgentConfig,
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
) -> Arc<TurnRecorder> {
    let store = HistoryStore::for_session(handle.home(), &handle.id());
    let turn_seq = turn_seq_for(agent_config, handle);
    let recorder = Arc::new(TurnRecorder::new(store.clone(), turn_seq, cwd));
    let file_restore_enabled = config.experimental.resolve_file_restore();
    agent_config.history_port = Some(Arc::new(SessionHistoryPort {
        recorder: recorder.clone(),
        store,
        handle: handle.clone(),
        cwd: cwd.to_path_buf(),
        file_restore_enabled,
    }));
    agent_config
        .extra_facts
        .insert("file_restore_enabled".into(), json!(file_restore_enabled));
    recorder
}

/// Finalize the turn's snapshots, append `file_changed` / `turn_diff` events
/// and return them for the turn result. Fail-open: errors become a note.
pub(crate) fn finish_turn(
    handle: &SessionHandle,
    history_turn: Arc<TurnRecorder>,
) -> Vec<SdkEvent> {
    match history_turn.finish() {
        Ok(Some(record)) => {
            let mut events = Vec::new();
            for file in &record.files {
                if let Ok(event) = handle.append_event(
                    "file_changed",
                    json!({
                        "turn_seq": record.turn_seq,
                        "path": file.path,
                        "before_hash": file.before_hash,
                        "after_hash": file.after_hash,
                        "op": file.op.as_str(),
                    }),
                ) {
                    events.push(event);
                }
            }
            if let Ok(event) = handle.append_event(
                "turn_diff",
                json!({ "turn_seq": record.turn_seq, "files": record.files }),
            ) {
                events.push(event);
            }
            events
        }
        Ok(None) => Vec::new(),
        Err(error) => handle
            .append_event(
                "note",
                json!({ "phase": "history", "error": error.to_string() }),
            )
            .into_iter()
            .collect(),
    }
}
