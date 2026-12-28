//! Shared search walk utilities for Grep/Glob (spec 0021b): timeout budget,
//! ignore-aware walkers, ripgrep type filters and line splitting via memchr.

use std::path::Path;
use std::time::{Duration, Instant};

use ignore::WalkBuilder;
use ignore::types::{Types, TypesBuilder};

/// Wall-clock budget for one search call.
pub struct SearchBudget {
    deadline: Instant,
}

impl SearchBudget {
    pub fn new() -> Self {
        Self::with_timeout_ms(crate::limits::SEARCH_TIMEOUT_MS)
    }

    pub fn with_timeout_ms(ms: u64) -> Self {
        Self {
            deadline: Instant::now() + Duration::from_millis(ms),
        }
    }

    pub fn expired(&self) -> bool {
        Instant::now() >= self.deadline
    }
}

/// Timeout seconds for user-facing warnings (integer like old copy: "20s").
pub fn timeout_secs() -> u64 {
    crate::limits::SEARCH_TIMEOUT_MS / 1000
}

/// Build the shared ignore-aware walker (hidden included; `.gitignore`,
/// `.ignore`, `.rgignore` respected unless `include_ignored`; VCS metadata
/// directories are always skipped).
pub fn walker(root: &Path, include_ignored: bool, types: Option<Types>) -> ignore::Walk {
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .require_git(false)
        .git_global(false)
        .git_ignore(!include_ignored)
        .ignore(!include_ignored)
        .git_exclude(!include_ignored)
        .parents(!include_ignored);
    if !include_ignored {
        builder.add_custom_ignore_filename(".rgignore");
    }
    if let Some(types) = types {
        builder.types(types);
    }
    builder.filter_entry(|entry| !crate::sensitive::is_vcs_metadata(entry.path()));
    builder.build()
}

/// Build a ripgrep file-type filter from one type name (e.g. `ts`, `py`).
pub fn type_filter(type_name: Option<&str>) -> Result<Option<Types>, String> {
    let Some(name) = type_name else {
        return Ok(None);
    };
    let mut builder = TypesBuilder::new();
    builder.add_defaults();
    builder.select(name);
    match builder.build() {
        Ok(types) => Ok(Some(types)),
        Err(e) => Err(format!("unrecognized file type '{name}': {e}")),
    }
}

/// Compile a glob filter (braces and `**` supported, `*` matches basenames).
pub fn glob_matcher(pattern: &str) -> Result<globset::GlobMatcher, String> {
    globset::GlobBuilder::new(pattern)
        .literal_separator(false)
        .build()
        .map(|glob| glob.compile_matcher())
        .map_err(|e| format!("invalid glob: {e}"))
}

/// Display a path relative to the search root (falls back to the file name
/// for a single-file search root).
pub fn rel_display(root: &Path, path: &Path) -> String {
    if path == root {
        return path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
    }
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Display a Grep result path relative to the working directory when inside
/// it (old workspace-relative copy), otherwise relative to the search root.
pub fn display_rel(cwd: &Path, root: &Path, path: &Path) -> String {
    let base = crate::path_policy::canonicalize_lenient(cwd);
    if let Ok(stripped) = path.strip_prefix(&base) {
        let text = stripped.to_string_lossy().replace('\\', "/");
        if !text.is_empty() {
            return text;
        }
    }
    rel_display(root, path)
}

/// Split text into lines with byte start offsets using `memchr` for the fast
/// path; strips CR from CRLF and never adds a phantom trailing line.
pub fn split_lines_with_starts(text: &str) -> Vec<(usize, &str)> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    for idx in memchr::memchr_iter(b'\n', bytes) {
        let mut line = &text[start..idx];
        if line.ends_with('\r') {
            line = &line[..line.len() - 1];
        }
        lines.push((start, line));
        start = idx + 1;
    }
    if start < text.len() {
        let mut line = &text[start..];
        if line.ends_with('\r') {
            line = &line[..line.len() - 1];
        }
        lines.push((start, line));
    }
    lines
}

/// Index of the line containing byte `pos` (starts are ascending).
pub fn line_index_for(starts: &[usize], pos: usize) -> usize {
    starts
        .partition_point(|&start| start <= pos)
        .saturating_sub(1)
}

/// Cap ordered output lines to `max_bytes`, keeping complete leading lines.
/// Returns the kept lines and whether anything was dropped.
pub fn cap_lines_bytes(lines: Vec<String>, max_bytes: usize) -> (Vec<String>, bool) {
    let mut kept = Vec::new();
    let mut used = 0usize;
    for line in lines {
        let cost = line.len() + 1;
        if used + cost > max_bytes {
            return (kept, true);
        }
        used += cost;
        kept.push(line);
    }
    (kept, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_lines_with_memchr_and_caps_complete_lines() {
        let lines = split_lines_with_starts("one\r\ntwo\nthree");
        let texts: Vec<&str> = lines.iter().map(|(_, line)| *line).collect();
        assert_eq!(texts, vec!["one", "two", "three"]);
        assert_eq!(lines[0].0, 0);
        assert_eq!(line_index_for(&[0, 5, 9], 7), 1);
        assert!(split_lines_with_starts("").is_empty());
        assert_eq!(split_lines_with_starts("a\n").len(), 1);
        let capped = cap_lines_bytes(vec!["aaaa".into(), "bbbb".into(), "cccc".into()], 10);
        assert_eq!(capped.0, vec!["aaaa", "bbbb"]);
        assert!(capped.1);
    }

    #[test]
    fn timeout_budget_expires_when_deadline_passed() {
        let active = SearchBudget::with_timeout_ms(60_000);
        assert!(!active.expired());
        let expired = SearchBudget::with_timeout_ms(0);
        assert!(expired.expired());
        assert_eq!(timeout_secs(), 20);
    }

    #[test]
    fn type_filter_rejects_unknown_type() {
        assert!(type_filter(Some("rust")).unwrap().is_some());
        assert!(type_filter(Some("definitely-not-a-type")).is_err());
    }
}
