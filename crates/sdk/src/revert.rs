//! SDK revert staging (spec 0023d): plan boundary via session crate, pre-revert
//! snapshot capture, composite multi-turn file restore, bounded files diff and
//! durable revert markers (`files:false` skips all file work).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use omnicode_history::{HistoryError, HistoryStore, MAX_DIFF_CHARS, turn_diff};
use omnicode_session::{MAIN_AGENT, RevertPlan, plan_revert_stage};
use serde::{Deserialize, Serialize};

use crate::errors::{SdkError, SdkResult};
use crate::session::SessionHandle;

/// Revert staging request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevertRequest {
    /// Explicit turn boundary (defaults to the last plan boundary).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<u64>,
    /// Restore files recorded in the undone turns (default true).
    #[serde(default = "default_true")]
    pub files: bool,
    /// Allow overwriting files that drifted since the recorded turns.
    #[serde(default)]
    pub force: bool,
}

fn default_true() -> bool {
    true
}

impl Default for RevertRequest {
    fn default() -> Self {
        Self {
            turn: None,
            files: true,
            force: false,
        }
    }
}

/// CAS snapshot captured before restore for one affected path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreRevertSnapshot {
    pub path: String,
    pub existed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

/// Outcome of one staged revert.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RevertReport {
    pub session_id: String,
    pub plan: RevertPlan,
    pub files_applied: bool,
    #[serde(default)]
    pub snapshots: Vec<PreRevertSnapshot>,
    #[serde(default)]
    pub restored: Vec<String>,
    #[serde(default)]
    pub deleted: Vec<String>,
    #[serde(default)]
    pub files_diff: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn history_error(error: HistoryError) -> SdkError {
    SdkError::runtime(error.to_string())
}

type FileRestore = (String, Option<Vec<u8>>, Option<Vec<u8>>);

fn io_error(error: std::io::Error) -> SdkError {
    SdkError::runtime(format!("io: {error}"))
}

impl SessionHandle {
    /// Plan and execute a staged revert: plan boundary → result plan, snapshot
    /// capture, composite file restore + diff (unless `files:false`), then
    /// durable `session_undone` markers and a `session_reverted` note.
    pub fn revert(&self, request: RevertRequest) -> SdkResult<RevertReport> {
        let id = self.id();
        let records =
            self.with_store(|store| store.records(&id, MAIN_AGENT).map_err(SdkError::from))?;
        let plan = plan_revert_stage(&records, request.turn, request.files)
            .map_err(|error| SdkError::config(error.to_string()))?;
        let mut snapshots: Vec<PreRevertSnapshot> = Vec::new();
        let mut restored: Vec<String> = Vec::new();
        let mut deleted: Vec<String> = Vec::new();
        let mut files_diff = String::new();
        let mut files_applied = false;
        let mut note: Option<String> = None;

        if request.files
            && plan.undo_count > 0
            && let Some(restore_turn) = plan.restore_turn
        {
            let store = HistoryStore::for_session(self.home(), &id);
            let turns = store.read_turns().map_err(history_error)?;
            let affected: Vec<_> = turns
                .into_iter()
                .filter(|turn| turn.turn_seq >= restore_turn)
                .collect();
            if affected.is_empty() {
                note = Some("no recorded file-history turns in the reverted range".into());
            } else {
                let meta = self.meta();
                let workspace_root = if meta.work_dir.trim().is_empty() {
                    self.options.cwd.clone()
                } else {
                    std::path::PathBuf::from(&meta.work_dir)
                };
                apply_composite_restore(
                    &store,
                    &affected,
                    restore_turn,
                    request.force,
                    &workspace_root,
                    &mut snapshots,
                    &mut restored,
                    &mut deleted,
                )?;
                files_diff = collect_diff(&store, &affected)?;
                files_applied = true;
            }
        } else if request.files && plan.undo_count == 0 {
            note = Some("nothing to revert".into());
        }

        self.with_store(|store| {
            store
                .record_revert_markers(&id, &plan, &restored, &deleted)
                .map_err(SdkError::from)
        })?;
        Ok(RevertReport {
            session_id: id,
            plan,
            files_applied,
            snapshots,
            restored,
            deleted,
            files_diff,
            note,
        })
    }
}

/// Apply the earliest pre-image per path across all undone turns after a full
/// preflight (missing snapshot, drift) so partial writes never happen.
#[allow(clippy::too_many_arguments)]
fn apply_composite_restore(
    store: &HistoryStore,
    affected: &[omnicode_history::TurnRecord],
    restore_turn: u64,
    force: bool,
    workspace_root: &Path,
    snapshots: &mut Vec<PreRevertSnapshot>,
    restored: &mut Vec<String>,
    deleted: &mut Vec<String>,
) -> SdkResult<()> {
    // (earliest before_hash, latest after_hash)
    let mut states: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
    let mut ordered: Vec<&omnicode_history::TurnRecord> = affected.iter().collect();
    ordered.sort_by_key(|turn| turn.turn_seq);
    for turn in &ordered {
        for file in &turn.files {
            match states.entry(file.path.clone()) {
                std::collections::btree_map::Entry::Vacant(slot) => {
                    slot.insert((file.before_hash.clone(), file.after_hash.clone()));
                }
                std::collections::btree_map::Entry::Occupied(mut slot) => {
                    slot.get_mut().1 = file.after_hash.clone();
                }
            }
        }
    }
    let blobs = store.blobs();
    let mut plan: Vec<FileRestore> = Vec::new();
    for (path, (before_hash, after_hash)) in &states {
        if let Some(hash) = before_hash
            && !blobs.has(hash)
        {
            return Err(history_error(HistoryError::MissingSnapshot {
                turn: restore_turn,
                path: path.clone(),
            }));
        }
        let target =
            omnicode_history::contained_path(path, workspace_root).map_err(history_error)?;
        let current = match fs::read(&target) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(io_error(error)),
        };
        let current_hash = current
            .as_ref()
            .map(|bytes| blake3::hash(bytes).to_hex().to_string());
        if !force && current_hash != *after_hash {
            return Err(history_error(HistoryError::Drift {
                turn: restore_turn,
                path: path.clone(),
                expected: after_hash.clone(),
                actual: current_hash,
            }));
        }
        let snapshot_hash = match &current {
            Some(bytes) => Some(blobs.put(bytes).map_err(SdkError::from)?),
            None => None,
        };
        snapshots.push(PreRevertSnapshot {
            path: path.clone(),
            existed: current.is_some(),
            hash: snapshot_hash,
        });
        let before_bytes = match before_hash {
            Some(hash) => Some(blobs.get(hash).map_err(SdkError::from)?),
            None => None,
        };
        plan.push((path.clone(), before_bytes, current));
    }
    for (path, before, current) in &plan {
        let target =
            omnicode_history::contained_path(path, workspace_root).map_err(history_error)?;
        match before {
            Some(bytes) => {
                write_atomic(&target, bytes)?;
                restored.push(path.clone());
            }
            None => {
                if current.is_some() {
                    fs::remove_file(&target).map_err(io_error)?;
                    deleted.push(path.clone());
                }
            }
        }
    }
    Ok(())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> SdkResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_error)?;
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let temp = path.with_file_name(format!(
        ".{name}.revert-{}-{}",
        std::process::id(),
        omnicode_kernel::now_ms()
    ));
    fs::write(&temp, bytes).map_err(io_error)?;
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(io_error(error));
    }
    Ok(())
}

fn collect_diff(
    store: &HistoryStore,
    affected: &[omnicode_history::TurnRecord],
) -> SdkResult<String> {
    let mut ordered: Vec<&omnicode_history::TurnRecord> = affected.iter().collect();
    ordered.sort_by_key(|turn| turn.turn_seq);
    let mut out = String::new();
    for turn in ordered {
        if out.chars().count() >= MAX_DIFF_CHARS {
            break;
        }
        let remaining = MAX_DIFF_CHARS.saturating_sub(out.chars().count());
        let diff = turn_diff(store, turn.turn_seq, remaining).map_err(history_error)?;
        out.push_str(&diff);
        if !out.ends_with('\n') && !out.is_empty() {
            out.push('\n');
        }
    }
    Ok(out)
}
