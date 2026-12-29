//! Store lock and orphan-pruning identity guard (spec 0023a).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{HistoryError, Result};

/// Exclusive lock file for one history/checkpoint store directory.
#[derive(Debug)]
pub struct StoreLock {
    path: PathBuf,
}

impl StoreLock {
    /// Acquire `<dir>/.lock`; a second holder gets [`HistoryError::Locked`].
    pub fn acquire(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(".lock");
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                use std::io::Write;
                let _ = writeln!(file, "pid={}", std::process::id());
                Ok(Self { path })
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                Err(HistoryError::Locked(path.display().to_string()))
            }
            Err(error) => Err(error.into()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Release the lock immediately (equivalent to dropping the guard).
    pub fn release(self) {}

    /// Whether a lock file currently exists on disk.
    pub fn is_held(dir: &Path) -> bool {
        dir.join(".lock").exists()
    }
}

impl Drop for StoreLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Filesystem identity of a directory (`dev`, `ino` on Unix).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirIdentity {
    pub dev: u64,
    pub ino: u64,
}

/// Recorded project-store identity used before deleting orphan history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreIdentity {
    pub worktree: String,
    pub parent_dev: u64,
    pub parent_ino: u64,
}

fn dir_identity(path: &Path) -> Result<Option<DirIdentity>> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(_) => return Ok(None),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(Some(DirIdentity {
            dev: metadata.dev(),
            ino: metadata.ino(),
        }))
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        Ok(None)
    }
}

/// Parent directory identity of `worktree` (falls back to `/` for roots).
pub fn parent_identity(worktree: &Path) -> Result<Option<DirIdentity>> {
    let parent = worktree
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("/"));
    dir_identity(parent)
}

/// Write `identity.json` beside a project's history store.
pub fn record_identity(store_dir: &Path, worktree: &Path) -> Result<StoreIdentity> {
    let Some(parent) = parent_identity(worktree)? else {
        return Err(HistoryError::Unsupported(
            "filesystem directory identity is unavailable on this platform".into(),
        ));
    };
    std::fs::create_dir_all(store_dir)?;
    let identity = StoreIdentity {
        worktree: worktree.to_string_lossy().into_owned(),
        parent_dev: parent.dev,
        parent_ino: parent.ino,
    };
    let path = store_dir.join("identity.json");
    let tmp = store_dir.join(format!(".tmp-identity-{}", std::process::id()));
    std::fs::write(&tmp, serde_json::to_string_pretty(&identity)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(identity)
}

/// Read `identity.json` when present.
pub fn read_identity(store_dir: &Path) -> Result<Option<StoreIdentity>> {
    let path = store_dir.join("identity.json");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    Ok(Some(serde_json::from_str(&text)?))
}

/// Pure pruning decision: history for an absent worktree is prunable only when
/// its recorded parent directory still exists with the same `dev`/`ino`.
/// Unmounted volumes (parent missing or identity changed) never prune.
pub fn orphan_prunable(
    identity: &StoreIdentity,
    observed_parent: Option<DirIdentity>,
    worktree_exists: bool,
) -> bool {
    if worktree_exists {
        return false;
    }
    matches!(
        observed_parent,
        Some(identity_now)
            if identity_now.dev == identity.parent_dev && identity_now.ino == identity.parent_ino
    )
}

/// Remove orphan project stores under `root` only when parent `dev`/`ino`
/// corroborates that the worktree's parent is still the same mounted volume.
/// Returns the removed store directory paths.
pub fn prune_orphan_stores(root: &Path) -> Result<Vec<String>> {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut removed = Vec::new();
    for entry in entries.flatten() {
        let store_dir = entry.path();
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let Some(identity) = read_identity(&store_dir)? else {
            continue;
        };
        let worktree = Path::new(&identity.worktree);
        let observed = parent_identity(worktree)?;
        if orphan_prunable(&identity, observed, worktree.exists()) {
            std::fs::remove_dir_all(&store_dir)?;
            removed.push(store_dir.to_string_lossy().into_owned());
        }
    }
    Ok(removed)
}
