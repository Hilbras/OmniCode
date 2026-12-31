//! Turn restore: put files back to their pre-turn state, refuse drift without
//! `--force`, delete files created in the turn and report typed errors for
//! missing snapshots (spec 0023a).

use std::io::{Read, Write};
use std::path::Path;

use crate::snapshot::{FileEntry, HistoryStore, normalize_path};
use crate::{HistoryError, Result, contained_path};

/// Outcome for one restored file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreOutcome {
    /// A pre-turn content blob was written back.
    Restored,
    /// A file created in the turn was deleted.
    Deleted,
}

/// One file's restore outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreFileOutcome {
    pub path: String,
    pub outcome: RestoreOutcome,
}

/// Result of restoring a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreReport {
    pub turn_seq: u64,
    pub files: Vec<RestoreFileOutcome>,
}

impl RestoreReport {
    /// Human/model-facing report.
    pub fn render(&self) -> String {
        let mut lines = vec![format!(
            "Restored turn {} ({} file(s)).",
            self.turn_seq,
            self.files.len()
        )];
        for file in &self.files {
            let verb = match file.outcome {
                RestoreOutcome::Restored => "restored",
                RestoreOutcome::Deleted => "deleted",
            };
            lines.push(format!("  {verb} {}", file.path));
        }
        lines.join("\n")
    }
}

/// Parsed `/restore` arguments: `[turn] [--force]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreArgs {
    pub turn: Option<u64>,
    pub force: bool,
}

/// Parse `/restore [turn] [--force]` (flag order is flexible).
pub fn parse_restore_args(raw: &str) -> std::result::Result<RestoreArgs, String> {
    let mut turn = None;
    let mut force = false;
    for token in raw.split_whitespace() {
        match token {
            "--force" | "-f" | "force" => force = true,
            other => {
                let parsed = other.parse::<u64>().map_err(|_| {
                    format!("invalid turn '{other}'; usage: /restore [turn] [--force]")
                })?;
                if turn.replace(parsed).is_some() {
                    return Err("usage: /restore [turn] [--force]".into());
                }
            }
        }
    }
    Ok(RestoreArgs { turn, force })
}

fn current_hash(path: &Path) -> Result<Option<String>> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_file() {
        return Err(HistoryError::InvalidPath(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    let mut file = std::fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(Some(hasher.finalize().to_hex().to_string()))
}

fn select_files(
    record_files: &[FileEntry],
    turn_seq: u64,
    paths: Option<&[String]>,
    cwd: &Path,
) -> Result<Vec<FileEntry>> {
    let Some(paths) = paths.filter(|paths| !paths.is_empty()) else {
        return Ok(record_files.to_vec());
    };
    let mut selected: Vec<FileEntry> = Vec::new();
    for raw in paths {
        let normalized = normalize_path(Path::new(raw), cwd);
        let entry = record_files
            .iter()
            .find(|file| file.path == normalized)
            .ok_or_else(|| HistoryError::MissingSnapshot {
                turn: turn_seq,
                path: normalized.clone(),
            })?;
        if !selected.iter().any(|existing| existing.path == entry.path) {
            selected.push(entry.clone());
        }
    }
    Ok(selected)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if path.is_dir() {
        return Err(HistoryError::InvalidPath(format!(
            "{} is a directory",
            path.display()
        )));
    }
    let tmp = path.with_file_name(format!(
        ".{}.omnicode-restore-{}-{}",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("file"),
        std::process::id(),
        omnicode_kernel::now_ms()
    ));
    let result = (|| -> Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_data()?;
        drop(file);
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Restore one recorded turn. `turn` defaults to the latest recorded turn;
/// `paths` defaults to every file the turn changed (relative paths resolve
/// against `cwd`). Without `force`, any file whose current content differs
/// from the recorded post-turn state refuses the whole restore with
/// [`HistoryError::Drift`]. Missing snapshot blobs return
/// [`HistoryError::MissingSnapshot`] before any file is written.
pub fn restore_turn(
    store: &HistoryStore,
    turn: Option<u64>,
    paths: Option<&[String]>,
    force: bool,
    cwd: &Path,
) -> Result<RestoreReport> {
    let turns = store.read_turns()?;
    let record = match turn {
        Some(turn_seq) => turns
            .into_iter()
            .rev()
            .find(|record| record.turn_seq == turn_seq)
            .ok_or(HistoryError::MissingTurn { turn: turn_seq })?,
        None => turns.into_iter().last().ok_or(HistoryError::NoTurns)?,
    };
    let selected = select_files(&record.files, record.turn_seq, paths, cwd)?;
    let blobs = store.blobs();

    // Preflight every target before any IO: missing snapshots and drift
    // refuse the whole restore atomically.
    for entry in &selected {
        if let Some(hash) = &entry.before_hash
            && !blobs.has(hash)
        {
            return Err(HistoryError::MissingSnapshot {
                turn: record.turn_seq,
                path: entry.path.clone(),
            });
        }
        let target = contained_path(&entry.path, cwd)?;
        let actual = current_hash(&target)?;
        if !force && actual != entry.after_hash {
            return Err(HistoryError::Drift {
                turn: record.turn_seq,
                path: entry.path.clone(),
                expected: entry.after_hash.clone(),
                actual,
            });
        }
    }

    let mut files = Vec::with_capacity(selected.len());
    for entry in selected {
        let target = contained_path(&entry.path, cwd)?;
        match &entry.before_hash {
            Some(hash) => {
                if !blobs.has(hash) {
                    return Err(HistoryError::MissingSnapshot {
                        turn: record.turn_seq,
                        path: entry.path.clone(),
                    });
                }
                let bytes = blobs.get(hash)?;
                write_atomic(&target, &bytes)?;
                files.push(RestoreFileOutcome {
                    path: entry.path,
                    outcome: RestoreOutcome::Restored,
                });
            }
            None => {
                match std::fs::remove_file(&target) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
                files.push(RestoreFileOutcome {
                    path: entry.path,
                    outcome: RestoreOutcome::Deleted,
                });
            }
        }
    }
    Ok(RestoreReport {
        turn_seq: record.turn_seq,
        files,
    })
}
