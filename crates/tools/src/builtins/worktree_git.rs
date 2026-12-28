//! Git worktree helpers: porcelain parsing, validation, safe command calls (0021e).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

use crate::limits::{GIT_WORKTREE_MAX_OUTPUT_CHARS, GIT_WORKTREE_TIMEOUT_MS};

const BRANCH_BAD_CHARS: &[char] = &['\0', ' ', '~', '^', ':', '?', '*', '[', '\\'];

#[derive(Debug, Clone, Default)]
pub(super) struct Entry {
    pub(super) path: String,
    head: Option<String>,
    branch: Option<String>,
    bare: bool,
    detached: bool,
    locked: bool,
    prunable: bool,
}

impl Entry {
    pub(super) fn to_json(&self) -> Value {
        let mut obj = json!({
            "path": self.path,
            "bare": self.bare,
            "detached": self.detached,
            "locked": self.locked,
            "prunable": self.prunable,
        });
        if let Some(head) = &self.head {
            obj["head"] = json!(head);
        }
        if let Some(branch) = &self.branch {
            obj["branch"] = json!(branch);
        }
        obj
    }
}

pub(super) fn clip(text: &str) -> String {
    if text.chars().count() <= GIT_WORKTREE_MAX_OUTPUT_CHARS {
        text.to_string()
    } else {
        format!(
            "{}…",
            text.chars()
                .take(GIT_WORKTREE_MAX_OUTPUT_CHARS)
                .collect::<String>()
        )
    }
}

pub(super) fn run_git(cwd: &Path, args: &[&str]) -> Result<(i32, String, String), String> {
    let _ = GIT_WORKTREE_TIMEOUT_MS;
    let output = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("failed to spawn git: {e}"))?;
    Ok((
        output.status.code().unwrap_or(-1),
        clip(&String::from_utf8_lossy(&output.stdout)),
        clip(&String::from_utf8_lossy(&output.stderr)),
    ))
}

pub(super) fn repo_root(cwd: &Path) -> Result<PathBuf, String> {
    let (code, stdout, stderr) = run_git(cwd, &["rev-parse", "--show-toplevel"])?;
    if code != 0 {
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            "not a git repository".to_string()
        } else {
            format!("not a git repository: {detail}")
        });
    }
    let text = stdout.trim();
    if text.is_empty() {
        return Err("not a git repository".to_string());
    }
    Ok(crate::path_policy::canonicalize_lenient(Path::new(text)))
}

pub(super) fn parse_porcelain(text: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut current = Entry::default();
    let flush = |current: &mut Entry, entries: &mut Vec<Entry>| {
        if !current.path.is_empty() {
            entries.push(std::mem::take(current));
        }
    };
    for line in text.lines() {
        if line.is_empty() {
            flush(&mut current, &mut entries);
            continue;
        }
        if let Some(rest) = line.strip_prefix("worktree ") {
            current.path = rest.to_string();
        } else if let Some(rest) = line.strip_prefix("HEAD ") {
            current.head = Some(rest.to_string());
        } else if let Some(rest) = line.strip_prefix("branch ") {
            current.branch = Some(rest.strip_prefix("refs/heads/").unwrap_or(rest).to_string());
        } else if line == "bare" {
            current.bare = true;
        } else if line == "detached" {
            current.detached = true;
        } else if line.starts_with("locked") {
            current.locked = true;
        } else if line.starts_with("prunable") {
            current.prunable = true;
        }
    }
    flush(&mut current, &mut entries);
    entries
}

pub(super) fn validate_branch(name: &str) -> Result<(), String> {
    if name.is_empty() || name.chars().count() > 200 {
        return Err("Branch name must be 1-200 characters.".into());
    }
    if name.starts_with('-') {
        return Err("Branch name must not start with \"-\".".into());
    }
    if name.ends_with('.') || name.ends_with('/') || name.ends_with(".lock") {
        return Err("Branch name has an invalid suffix.".into());
    }
    if name.contains("..") || name.contains("@{") || name.contains("//") {
        return Err("Branch name contains an invalid sequence.".into());
    }
    if name
        .chars()
        .any(|c| BRANCH_BAD_CHARS.contains(&c) || c.is_control() || c == '\u{7f}')
    {
        return Err("Branch name contains a character git rejects.".into());
    }
    Ok(())
}

pub(super) fn validate_ref(name: &str) -> Result<(), String> {
    if name.starts_with('-') {
        return Err("Base revision must not start with \"-\".".into());
    }
    if name
        .chars()
        .any(|c| BRANCH_BAD_CHARS.contains(&c) || c.is_control() || c == '\u{7f}')
    {
        return Err("Base revision contains a character git rejects.".into());
    }
    Ok(())
}

pub(super) fn same_path(left: &Path, right: &Path) -> bool {
    crate::path_policy::canonicalize_lenient(left)
        == crate::path_policy::canonicalize_lenient(right)
}

pub(super) fn git_failure(stderr: &str, prefix: &str) -> String {
    let detail = stderr.trim();
    if detail.is_empty() {
        prefix.to_string()
    } else {
        format!("{prefix}: {detail}")
    }
}
