//! Subdirectory `AGENTS.md` hints with a per-session cache.
//!
//! For a file inside the workdir, walk from its directory up to the workdir
//! root (never above it, never outside it), collect `AGENTS.md` files and
//! return the ones not already shown in the startup prompt or delivered
//! earlier unchanged. The returned block is capped head+tail at 32 KiB with a
//! truncation marker. Hints are appended to successful Read/Write/Edit results
//! through [`append_hints`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use crate::contract::{ToolContext, ToolResult};

/// Maximum bytes of hint text delivered per tool result (before marker).
pub const MAX_HINT_BYTES: usize = 32 * 1024;
/// Hint file name collected while walking up to the workdir root.
pub const HINT_FILE: &str = "AGENTS.md";

#[derive(Debug, Clone, PartialEq, Eq)]
struct SeenHint {
    hash: String,
    mtime: Option<SystemTime>,
}

#[derive(Debug)]
struct Inner {
    root: PathBuf,
    /// Files already rendered in the startup system prompt (path -> hash).
    startup: HashMap<PathBuf, String>,
    /// Files delivered as hints in this session (path -> hash + mtime).
    seen: HashMap<PathBuf, SeenHint>,
}

/// Per-session hint cache, cheap to share through `Arc` in `ToolContext`.
#[derive(Debug)]
pub struct HintCache {
    inner: Mutex<Inner>,
}

impl HintCache {
    /// Create a cache rooted at `workdir` (canonicalized when it exists).
    pub fn new(workdir: impl AsRef<Path>) -> Self {
        Self {
            inner: Mutex::new(Inner {
                root: canonical_key(workdir.as_ref()),
                startup: HashMap::new(),
                seen: HashMap::new(),
            }),
        }
    }

    /// Canonical workdir root for this cache.
    pub fn workdir(&self) -> PathBuf {
        self.lock().root.clone()
    }

    /// Record a file that is already part of the startup prompt (skip it until
    /// its content hash changes).
    pub fn seed_startup(&self, path: impl AsRef<Path>, hash: impl Into<String>) {
        let key = canonical_key(path.as_ref());
        self.lock().startup.insert(key, hash.into());
    }

    /// Record several startup-prompt files at once.
    pub fn seed_startup_hashes(&self, files: impl IntoIterator<Item = (PathBuf, String)>) {
        let mut inner = self.lock();
        for (path, hash) in files {
            inner.startup.insert(canonical_key(&path), hash);
        }
    }

    /// Hints that should be appended for a tool operating on `file_path`.
    ///
    /// Returns `None` for paths outside the workdir, when no `AGENTS.md`
    /// exists, or when every candidate is already in the startup prompt or
    /// unchanged since last delivery.
    pub fn hints_for(&self, file_path: &Path) -> Option<String> {
        let canonical = std::fs::canonicalize(file_path).ok()?;
        let mut inner = self.lock();
        if !canonical.starts_with(&inner.root) {
            return None;
        }
        let mut dirs: Vec<PathBuf> = Vec::new();
        let mut dir = canonical.parent()?.to_path_buf();
        loop {
            dirs.push(dir.clone());
            if dir == inner.root {
                break;
            }
            match dir.parent() {
                Some(parent) if parent.starts_with(&inner.root) => dir = parent.to_path_buf(),
                _ => break,
            }
        }

        let mut fresh: Vec<(PathBuf, String)> = Vec::new();
        for dir in dirs {
            let candidate = dir.join(HINT_FILE);
            if !candidate.is_file() {
                continue;
            }
            let key = canonical_key(&candidate);
            if key == canonical {
                // Don't hint a file with its own previous content.
                continue;
            }
            let Ok(bytes) = std::fs::read(&candidate) else {
                continue;
            };
            let hash = hash_bytes(&bytes);
            let mtime = std::fs::metadata(&candidate)
                .ok()
                .and_then(|meta| meta.modified().ok());
            if inner.startup.get(&key).is_some_and(|h| h == &hash) {
                continue;
            }
            if let Some(seen) = inner.seen.get(&key).cloned()
                && seen.hash == hash
            {
                // Content unchanged: refresh mtime (invalidation bookkeeping).
                if seen.mtime != mtime {
                    inner.seen.insert(
                        key,
                        SeenHint {
                            hash: hash.clone(),
                            mtime,
                        },
                    );
                }
                continue;
            }
            // First delivery, or mtime/hash changed: invalidate and deliver.
            let content = String::from_utf8_lossy(&bytes).into_owned();
            fresh.push((candidate, content));
            inner.seen.insert(key, SeenHint { hash, mtime });
        }
        if fresh.is_empty() {
            return None;
        }
        let mut out = String::from("## AGENTS.md hints\n");
        for (path, content) in fresh {
            out.push_str(&format!(
                "\n### {}\n\n{}\n",
                path.display(),
                content.trim_end()
            ));
        }
        Some(cap_head_tail(out.trim_end(), MAX_HINT_BYTES))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// blake3 hex content hash used for startup/seen comparisons.
pub fn hash_bytes(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Append new hints to a successful tool result (errors stay untouched).
pub fn append_hints(mut result: ToolResult, ctx: &ToolContext, path: &Path) -> ToolResult {
    if result.is_error {
        return result;
    }
    let Some(cache) = &ctx.hint_cache else {
        return result;
    };
    let Some(hints) = cache.hints_for(path) else {
        return result;
    };
    if !result.content.is_empty() {
        result.content.push_str("\n\n");
    }
    result.content.push_str(&hints);
    result
}

/// Head+tail cap with an omission marker; never splits a UTF-8 character.
pub fn cap_head_tail(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let head_budget = max_bytes / 2;
    let tail_budget = max_bytes - head_budget;
    let head_end = floor_boundary(text, head_budget);
    let tail_start = ceil_boundary(text, text.len().saturating_sub(tail_budget));
    let omitted = tail_start.saturating_sub(head_end);
    format!(
        "{}\n… [AGENTS.md hint truncated: {omitted} bytes omitted] …\n{}",
        &text[..head_end],
        &text[tail_start..]
    )
}

fn floor_boundary(text: &str, mut index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn ceil_boundary(text: &str, mut index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }
    while index < text.len() && !text.is_char_boundary(index) {
        index += 1;
    }
    index
}

fn canonical_key(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| absolute_lexical(path))
}

fn absolute_lexical(path: &Path) -> PathBuf {
    let combined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    crate::path_policy::normalize_lexical(&combined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cap_keeps_head_and_tail_without_splitting_utf8() {
        let text = format!("HEAD-{}é-TAIL", "x".repeat(200));
        let capped = cap_head_tail(&text, 64);
        assert!(capped.starts_with("HEAD-"));
        assert!(capped.contains("AGENTS.md hint truncated"));
        assert!(capped.ends_with("-TAIL"));
        assert!(capped.len() < 128);
        assert_eq!(cap_head_tail("short", 64), "short");
    }
}
