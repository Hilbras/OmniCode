//! Optional git-backed checkpoint store using shared refs (spec 0023a).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::{HistoryError, Result};

const CHECKPOINT_REF_PREFIX: &str = "refs/omnicode/checkpoints/";

/// One git checkpoint ref.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCheckpoint {
    pub label: String,
    pub hash: String,
}

/// Optional git-backed checkpoint store. Snapshots live in a separate bare
/// repository at `<root>/git` and are referenced by
/// `refs/omnicode/checkpoints/<label>` (shared refs); the user's repository
/// index and working tree are never modified.
#[derive(Debug, Clone)]
pub struct GitCheckpointStore {
    worktree: PathBuf,
    root: PathBuf,
}

impl GitCheckpointStore {
    pub fn new(worktree: impl Into<PathBuf>, root: impl Into<PathBuf>) -> Self {
        Self {
            worktree: worktree.into(),
            root: root.into(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn worktree(&self) -> &Path {
        &self.worktree
    }

    pub fn git_dir(&self) -> PathBuf {
        self.root.join("git")
    }

    /// Whether the `git` executable is available.
    pub fn available() -> bool {
        Command::new("git")
            .arg("--version")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }

    fn validate_label(label: &str) -> Result<()> {
        let valid = !label.is_empty()
            && label.len() <= 128
            && !label.starts_with('.')
            && !label.contains("..")
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
        if valid {
            Ok(())
        } else {
            Err(HistoryError::InvalidPath(format!(
                "invalid checkpoint label: {label:?}"
            )))
        }
    }

    fn git_output(args: &[OsString], envs: &[(&str, OsString)], cwd: &Path) -> Result<String> {
        let mut command = Command::new("git");
        command.args(args).current_dir(cwd);
        for (key, value) in envs {
            command.env(key, value);
        }
        let output = command
            .output()
            .map_err(|error| HistoryError::Git(format!("git unavailable: {error}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(HistoryError::Git(format!(
                "git {} failed: {}",
                args.first()
                    .map(|arg| arg.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                stderr.trim()
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    fn ensure_repo(&self) -> Result<()> {
        if !Self::available() {
            return Err(HistoryError::Unsupported(
                "git executable not available".into(),
            ));
        }
        std::fs::create_dir_all(&self.root)?;
        let git_dir = self.git_dir();
        if !git_dir.join("HEAD").exists() {
            let args: Vec<OsString> = vec![
                "init".into(),
                "--bare".into(),
                "--quiet".into(),
                git_dir.into_os_string(),
            ];
            Self::git_output(&args, &[], &self.root)?;
        }
        Ok(())
    }

    /// Snapshot the worktree into the shadow bare repo and point
    /// `refs/omnicode/checkpoints/<label>` at the resulting commit.
    pub fn checkpoint(&self, label: &str) -> Result<String> {
        Self::validate_label(label)?;
        self.ensure_repo()?;
        let worktree =
            std::fs::canonicalize(&self.worktree).unwrap_or_else(|_| self.worktree.clone());
        let git_dir = self.git_dir();
        let index = self.root.join(format!(
            ".index-{}-{}",
            std::process::id(),
            omnicode_kernel::now_ms()
        ));
        let result = (|| -> Result<String> {
            let base: Vec<OsString> = vec![
                "--git-dir".into(),
                git_dir.clone().into_os_string(),
                "--work-tree".into(),
                worktree.clone().into_os_string(),
            ];
            let mut add = base.clone();
            add.extend(["add".into(), "-A".into()]);
            Self::git_output(
                &add,
                &[("GIT_INDEX_FILE", index.clone().into_os_string())],
                &worktree,
            )?;
            let mut write_tree = base.clone();
            write_tree.push("write-tree".into());
            let tree = Self::git_output(
                &write_tree,
                &[("GIT_INDEX_FILE", index.clone().into_os_string())],
                &worktree,
            )?;
            let commit_args = vec![
                "--git-dir".into(),
                git_dir.clone().into_os_string(),
                "commit-tree".into(),
                OsString::from(tree),
                "-m".into(),
                OsString::from(format!("omnicode checkpoint: {label}")),
            ];
            let envs = [
                ("GIT_AUTHOR_NAME", OsString::from("OmniCode")),
                ("GIT_AUTHOR_EMAIL", OsString::from("omnicode@localhost")),
                ("GIT_COMMITTER_NAME", OsString::from("OmniCode")),
                ("GIT_COMMITTER_EMAIL", OsString::from("omnicode@localhost")),
            ];
            let commit = Self::git_output(&commit_args, &envs, &worktree)?;
            let ref_name = format!("{CHECKPOINT_REF_PREFIX}{label}");
            let update = vec![
                "--git-dir".into(),
                git_dir.into_os_string(),
                "update-ref".into(),
                ref_name.into(),
                commit.clone().into(),
            ];
            Self::git_output(&update, &[], &worktree)?;
            Ok(commit)
        })();
        let _ = std::fs::remove_file(&index);
        result
    }

    /// List checkpoint refs in label order.
    pub fn list(&self) -> Result<Vec<GitCheckpoint>> {
        if !self.git_dir().join("HEAD").exists() {
            return Ok(Vec::new());
        }
        let args: Vec<OsString> = vec![
            "--git-dir".into(),
            self.git_dir().into_os_string(),
            "for-each-ref".into(),
            "--format=%(refname)%09%(objectname)".into(),
            CHECKPOINT_REF_PREFIX.into(),
        ];
        let output = Self::git_output(&args, &[], &self.root)?;
        let mut checkpoints = Vec::new();
        for line in output.lines() {
            let Some((refname, hash)) = line.split_once('\t') else {
                continue;
            };
            if let Some(label) = refname.strip_prefix(CHECKPOINT_REF_PREFIX) {
                checkpoints.push(GitCheckpoint {
                    label: label.to_string(),
                    hash: hash.to_string(),
                });
            }
        }
        checkpoints.sort_by(|a, b| a.label.cmp(&b.label));
        Ok(checkpoints)
    }

    /// Remove one checkpoint ref; returns `false` when it did not exist.
    pub fn remove(&self, label: &str) -> Result<bool> {
        Self::validate_label(label)?;
        if !self
            .list()?
            .iter()
            .any(|checkpoint| checkpoint.label == label)
        {
            return Ok(false);
        }
        let ref_name = format!("{CHECKPOINT_REF_PREFIX}{label}");
        let args: Vec<OsString> = vec![
            "--git-dir".into(),
            self.git_dir().into_os_string(),
            "update-ref".into(),
            "-d".into(),
            ref_name.into(),
        ];
        Self::git_output(&args, &[], &self.root)?;
        Ok(true)
    }
}
