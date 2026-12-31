//! SDK workspace helpers (spec 0023a): additional workspace roots from config
//! `[workspace] additional_dirs` and project-local `.omnicode/local.toml`.

use std::path::{Path, PathBuf};

use omnicode_config::{Config, read_local_workspace, write_local_workspace};

use crate::errors::{SdkError, SdkResult};

fn expand_home(raw: &str) -> PathBuf {
    if raw == "~" || raw.starts_with("~/") {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        if raw == "~" {
            return home;
        }
        return home.join(&raw[2..]);
    }
    PathBuf::from(raw)
}

fn resolve_lenient(raw: &str, work_dir: &Path) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let expanded = expand_home(trimmed);
    let absolute = if expanded.is_absolute() {
        expanded
    } else {
        work_dir.join(expanded)
    };
    Some(omnicode_tools::path_policy::canonicalize_lenient(&absolute))
}

/// Effective additional workspace roots: config `[workspace] additional_dirs`
/// followed by `.omnicode/local.toml` entries, deduped in order.
///
/// Project-local `.omnicode/local.toml` entries are honored only for a
/// trusted workspace ([`additional_dirs_trusted`]).
pub fn additional_dirs(config: &Config, work_dir: &Path) -> Vec<PathBuf> {
    additional_dirs_trusted(config, work_dir, true)
}

/// Like [`additional_dirs`], but `.omnicode/local.toml` (repo-controlled) is
/// ignored unless `trusted`. Config `[workspace] additional_dirs` come from
/// user-owned config and always apply.
pub fn additional_dirs_trusted(config: &Config, work_dir: &Path, trusted: bool) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push = |raw: &str| {
        if let Some(path) = resolve_lenient(raw, work_dir)
            && !out.contains(&path)
        {
            out.push(path);
        }
    };
    for raw in &config.workspace.additional_dirs {
        push(raw);
    }
    if trusted && let Ok(local) = read_local_workspace(work_dir) {
        for raw in &local.additional_dirs {
            push(raw);
        }
    }
    out
}

/// Effective additional workspace roots as display strings (prompt context).
pub fn additional_dir_strings(config: &Config, work_dir: &Path) -> Vec<String> {
    additional_dir_strings_trusted(config, work_dir, true)
}

/// Like [`additional_dir_strings`], gating project-local entries on trust.
pub fn additional_dir_strings_trusted(
    config: &Config,
    work_dir: &Path,
    trusted: bool,
) -> Vec<String> {
    additional_dirs_trusted(config, work_dir, trusted)
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

/// Project-local additional dirs from `.omnicode/local.toml` (raw entries).
pub fn local_dirs(work_dir: &Path) -> SdkResult<Vec<String>> {
    read_local_workspace(work_dir)
        .map(|section| section.additional_dirs)
        .map_err(|error| SdkError::config(error.to_string()))
}

/// Add one directory to `.omnicode/local.toml` (`[workspace]
/// additional_dirs`). The path must exist and be a directory; duplicates are
/// ignored. Returns the remembered local list.
pub fn add_dir(work_dir: &Path, raw: &str) -> SdkResult<Vec<String>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(SdkError::config(
            "Usage: /add-dir <path> — or /add-dir list to list additional directories.",
        ));
    }
    let expanded = expand_home(trimmed);
    let absolute = if expanded.is_absolute() {
        expanded
    } else {
        work_dir.join(expanded)
    };
    let canonical = std::fs::canonicalize(&absolute).map_err(|error| {
        SdkError::config(format!(
            "workspace directory '{raw}' is not accessible: {error}"
        ))
    })?;
    if !canonical.is_dir() {
        return Err(SdkError::config(format!("'{raw}' is not a directory")));
    }
    let text = canonical.to_string_lossy().into_owned();
    let mut section =
        read_local_workspace(work_dir).map_err(|error| SdkError::config(error.to_string()))?;
    let already_present = section
        .additional_dirs
        .iter()
        .any(|existing| resolve_lenient(existing, work_dir).is_some_and(|path| path == canonical));
    if !already_present {
        section.additional_dirs.push(text);
        write_local_workspace(work_dir, &section)
            .map_err(|error| SdkError::config(error.to_string()))?;
    }
    Ok(section.additional_dirs)
}
