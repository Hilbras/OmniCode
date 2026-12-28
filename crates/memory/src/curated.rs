//! Bounded curated memory files (`MEMORY.md` 2,200 chars, `USER.md` 1,375
//! chars), `§`-delimited entries, usage headers and the frozen session-start
//! snapshot (spec 0022b).
//!
//! Writes never silently truncate: an over-limit edit returns a typed error
//! and leaves the file unchanged. A snapshot captured at session start stays
//! stable for that session; later writes are visible to the next session.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{MemoryError, limits};

/// Which curated file/tool target an operation addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CuratedTarget {
    Memory,
    User,
}

impl CuratedTarget {
    pub fn key(self) -> &'static str {
        match self {
            CuratedTarget::Memory => "memory",
            CuratedTarget::User => "user",
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            CuratedTarget::Memory => limits::CURATED_MEMORY_FILE,
            CuratedTarget::User => limits::CURATED_USER_FILE,
        }
    }

    pub fn limit(self) -> usize {
        match self {
            CuratedTarget::Memory => limits::CURATED_MEMORY_LIMIT_CHARS,
            CuratedTarget::User => limits::CURATED_USER_LIMIT_CHARS,
        }
    }

    pub fn header(self) -> &'static str {
        match self {
            CuratedTarget::Memory => "MEMORY (your personal notes)",
            CuratedTarget::User => "USER PROFILE (who the user is)",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "memory" => Some(CuratedTarget::Memory),
            "user" => Some(CuratedTarget::User),
            _ => None,
        }
    }
}

/// Character usage of one curated store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuratedUsage {
    pub current: usize,
    pub limit: usize,
    pub percent: usize,
    /// Human usage line used in the snapshot header.
    pub line: String,
}

impl CuratedUsage {
    fn new(current: usize, limit: usize) -> Self {
        let percent = current
            .saturating_mul(100)
            .checked_div(limit)
            .unwrap_or(0)
            .min(100);
        let line = format!(
            "{percent}% — {}/{} chars",
            with_thousands(current),
            with_thousands(limit)
        );
        Self {
            current,
            limit,
            percent,
            line,
        }
    }
}

/// Result of a successful curated edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuratedOutcome {
    pub changed: bool,
    pub message: String,
    pub usage: CuratedUsage,
    pub entry_count: usize,
}

/// Live curated memory state backed by `MEMORY.md` and `USER.md`.
#[derive(Debug, Clone)]
pub struct CuratedMemory {
    dir: PathBuf,
    memory: Vec<String>,
    user: Vec<String>,
}

impl CuratedMemory {
    /// Load both curated files from `dir` (missing files are empty). An
    /// existing but unreadable/non-UTF-8 file is a typed error so a later save
    /// can never overwrite data it could not read.
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, MemoryError> {
        let dir = dir.as_ref().to_path_buf();
        let memory = load_entries(&dir, CuratedTarget::Memory)?;
        let user = load_entries(&dir, CuratedTarget::User)?;
        Ok(Self { dir, memory, user })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn entries(&self, target: CuratedTarget) -> &[String] {
        match target {
            CuratedTarget::Memory => &self.memory,
            CuratedTarget::User => &self.user,
        }
    }

    pub fn usage(&self, target: CuratedTarget) -> CuratedUsage {
        let current = self
            .entries(target)
            .join(limits::CURATED_ENTRY_DELIMITER)
            .chars()
            .count();
        CuratedUsage::new(current, target.limit())
    }

    /// Render the system-prompt block for one target (`None` when empty).
    /// Includes the old-style separator lines, header and usage indicator.
    pub fn render_block(&self, target: CuratedTarget) -> Option<String> {
        let entries = self.entries(target);
        if entries.is_empty() {
            return None;
        }
        let content = entries.join(limits::CURATED_ENTRY_DELIMITER);
        let usage = CuratedUsage::new(content.chars().count(), target.limit());
        let sep = "═".repeat(46);
        Some(format!(
            "{sep}\n{} [{}]\n{sep}\n{content}",
            target.header(),
            usage.line
        ))
    }

    /// Append an entry; duplicate entries are a no-op. Over-limit additions
    /// fail with [`MemoryError::CuratedOverLimit`] and write nothing.
    pub fn add(
        &mut self,
        target: CuratedTarget,
        content: &str,
    ) -> Result<CuratedOutcome, MemoryError> {
        let content = content.trim();
        if content.is_empty() {
            return Err(MemoryError::EmptyContent);
        }
        let mut entries = self.entries(target).to_vec();
        if entries.iter().any(|entry| entry == content) {
            return Ok(self.outcome(target, false, "Entry already exists (no duplicate added)."));
        }
        entries.push(content.to_string());
        let total = joined_len(&entries);
        let limit = target.limit();
        if total > limit {
            return Err(over_limit(target, total, limit));
        }
        self.persist(target, entries)?;
        Ok(self.outcome(target, true, "Entry added."))
    }

    /// Replace the single span `old_text` with `new_text` inside one entry.
    pub fn patch(
        &mut self,
        target: CuratedTarget,
        old_text: &str,
        new_text: &str,
    ) -> Result<CuratedOutcome, MemoryError> {
        if old_text.is_empty() {
            return Err(MemoryError::CuratedInvalid(
                "old_text must not be empty".into(),
            ));
        }
        if new_text.trim().is_empty() {
            return Err(MemoryError::CuratedInvalid(
                "new_text must not be empty; use remove to delete an entry".into(),
            ));
        }
        let entries = self.entries(target);
        let index = locate(entries, target, old_text)?;
        let entry = &entries[index];
        let occurrences = entry.matches(old_text).count();
        if occurrences > 1 {
            return Err(MemoryError::CuratedAmbiguous {
                target: target.file_name().to_string(),
                query: old_text.to_string(),
                matches: vec![preview(entry, 80)],
            });
        }
        let patched = entry.replacen(old_text, new_text, 1);
        if patched == *entry {
            return Err(MemoryError::CuratedInvalid(
                "patch is a no-op: text is unchanged".into(),
            ));
        }
        let mut next = entries.to_vec();
        next[index] = patched;
        let total = joined_len(&next);
        let limit = target.limit();
        if total > limit {
            return Err(over_limit(target, total, limit));
        }
        self.persist(target, next)?;
        Ok(self.outcome(target, true, "Entry patched."))
    }

    /// Remove the single entry containing `old_text`.
    pub fn remove(
        &mut self,
        target: CuratedTarget,
        old_text: &str,
    ) -> Result<CuratedOutcome, MemoryError> {
        if old_text.is_empty() {
            return Err(MemoryError::CuratedInvalid(
                "old_text must not be empty".into(),
            ));
        }
        let entries = self.entries(target);
        let index = locate(entries, target, old_text)?;
        let mut next = entries.to_vec();
        next.remove(index);
        self.persist(target, next)?;
        Ok(self.outcome(target, true, "Entry removed."))
    }

    fn persist(&mut self, target: CuratedTarget, next: Vec<String>) -> Result<(), MemoryError> {
        let path = self.dir.join(target.file_name());
        atomic_write(&path, &next.join(limits::CURATED_ENTRY_DELIMITER))?;
        match target {
            CuratedTarget::Memory => self.memory = next,
            CuratedTarget::User => self.user = next,
        }
        Ok(())
    }

    fn outcome(&self, target: CuratedTarget, changed: bool, message: &str) -> CuratedOutcome {
        CuratedOutcome {
            changed,
            message: message.to_string(),
            usage: self.usage(target),
            entry_count: self.entries(target).len(),
        }
    }
}

fn load_entries(dir: &Path, target: CuratedTarget) -> Result<Vec<String>, MemoryError> {
    let path = dir.join(target.file_name());
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(MemoryError::CuratedRead {
                file: target.file_name().to_string(),
                reason: error.to_string(),
            });
        }
    };
    let text = String::from_utf8(bytes).map_err(|error| MemoryError::CuratedRead {
        file: target.file_name().to_string(),
        reason: format!("invalid UTF-8: {error}"),
    })?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut entries: Vec<String> = Vec::new();
    for raw in text.split(limits::CURATED_ENTRY_DELIMITER) {
        let entry = raw.trim();
        if entry.is_empty() {
            continue;
        }
        if !entries.iter().any(|existing| existing == entry) {
            entries.push(entry.to_string());
        }
    }
    Ok(entries)
}

fn locate(entries: &[String], target: CuratedTarget, query: &str) -> Result<usize, MemoryError> {
    if let Some(index) = entries.iter().position(|entry| entry == query) {
        return Ok(index);
    }
    let matches: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.contains(query))
        .map(|(index, _)| index)
        .collect();
    match matches.len() {
        0 => Err(MemoryError::CuratedNotFound {
            target: target.file_name().to_string(),
            query: query.to_string(),
        }),
        1 => Ok(matches[0]),
        _ => Err(MemoryError::CuratedAmbiguous {
            target: target.file_name().to_string(),
            query: query.to_string(),
            matches: matches
                .iter()
                .map(|index| preview(&entries[*index], 80))
                .collect(),
        }),
    }
}

fn preview(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(3)).collect();
    out.push_str("...");
    out
}

fn joined_len(entries: &[String]) -> usize {
    entries
        .join(limits::CURATED_ENTRY_DELIMITER)
        .chars()
        .count()
}

fn over_limit(target: CuratedTarget, new_total: usize, limit: usize) -> MemoryError {
    MemoryError::CuratedOverLimit {
        target: target.file_name().to_string(),
        new_total,
        limit,
        over: new_total.saturating_sub(limit),
    }
}

fn with_thousands(value: usize) -> String {
    let raw = value.to_string();
    let mut out = String::new();
    for (index, ch) in raw.chars().enumerate() {
        if index > 0 && (raw.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn atomic_write(path: &Path, text: &str) -> Result<(), MemoryError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("curated");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".{name}.tmp-{}-{seq}", process::id()));
    let result = (|| -> Result<(), MemoryError> {
        let mut file = File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
