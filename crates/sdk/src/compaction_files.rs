//! Touched-files tracking + restoration (old `fullCompaction/touchedFilesTracker.ts`
//! and `fileRestoration.ts`): remember which files the agent read or wrote so
//! a compaction can restore bounded, re-fenced copies into the model view.

use std::collections::BTreeMap;

/// Old `DEFAULT_TRACKED_FILES`.
pub const DEFAULT_TRACKED_FILES: usize = 64;

/// Old `RecentlyTouchedFile`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentlyTouchedFile {
    pub path: String,
    pub last_operation: TouchedOperation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchedOperation {
    Read,
    Write,
}

/// Old `RecentlyTouchedFilesTracker`: insertion-ordered, most recent first
/// on `list`, bounded at `limit`; a read after a write keeps the write.
pub struct RecentlyTouchedFilesTracker {
    files: Vec<(String, TouchedOperation)>,
    limit: usize,
}

impl RecentlyTouchedFilesTracker {
    pub fn new(limit: usize) -> Self {
        let limit = if limit >= 1 {
            limit
        } else {
            DEFAULT_TRACKED_FILES
        };
        Self {
            files: Vec::new(),
            limit,
        }
    }

    /// Old `record`: returns true when a file was recorded.
    pub fn record(&mut self, tool_name: &str, args: &serde_json::Value, is_error: bool) -> bool {
        if is_error {
            return false;
        }
        let operation = match tool_name {
            "Read" | "ReadMediaFile" => TouchedOperation::Read,
            "Write" | "Edit" | "NotebookEdit" | "ApplyPatch" => TouchedOperation::Write,
            _ => return false,
        };
        let Some(path) = path_from_args(args) else {
            return false;
        };
        if let Some((_, prev)) = self.files.iter().find(|(p, _)| p == &path) {
            // A read after a write keeps the write: the model needs what it changed.
            if *prev == TouchedOperation::Write && operation == TouchedOperation::Read {
                return false;
            }
            self.files.retain(|(p, _)| p != &path);
        }
        self.files.push((path, operation));
        while self.files.len() > self.limit {
            self.files.remove(0);
        }
        true
    }

    /// Most recent first.
    pub fn list(&self) -> Vec<RecentlyTouchedFile> {
        self.files
            .iter()
            .rev()
            .map(|(path, last_operation)| RecentlyTouchedFile {
                path: path.clone(),
                last_operation: *last_operation,
            })
            .collect()
    }

    pub fn clear(&mut self) {
        self.files.clear();
    }
}

fn path_from_args(args: &serde_json::Value) -> Option<String> {
    let obj = args.as_object()?;
    for key in ["file_path", "path", "notebook_path", "target_file"] {
        if let Some(value) = obj.get(key).and_then(|v| v.as_str())
            && !value.trim().is_empty()
        {
            return Some(value.to_string());
        }
    }
    None
}

/// Old `POST_COMPACTION_FILES_HEADING`.
pub const POST_COMPACTION_FILES_HEADING: &str = "## Files Touched Before Compaction";

/// Old `RestorableFile`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestorableFile {
    pub path: String,
    pub content: String,
    pub truncated: bool,
}

/// Old `RestorationConfig`.
#[derive(Debug, Clone, Copy)]
pub struct RestorationConfig {
    pub max_files: usize,
    pub max_chars_per_file: usize,
    pub max_total_chars: usize,
    pub max_failures_per_path: usize,
}

impl Default for RestorationConfig {
    fn default() -> Self {
        Self {
            max_files: 5,
            max_chars_per_file: 4_000,
            max_total_chars: 16_000,
            max_failures_per_path: 2,
        }
    }
}

/// Old `RestoreResult`.
#[derive(Debug, Clone, Default)]
pub struct RestoreResult {
    pub files: Vec<RestorableFile>,
    pub omitted: usize,
    pub failures: BTreeMap<String, usize>,
    pub text: Option<String>,
}

/// Old `selectRestorableFiles`: dedupe, writes win over reads, cap.
pub fn select_restorable_files(
    files: &[RecentlyTouchedFile],
    max_files: usize,
) -> Vec<RecentlyTouchedFile> {
    let mut seen = std::collections::BTreeSet::new();
    let mut ordered: Vec<RecentlyTouchedFile> = Vec::new();
    let mut sorted: Vec<&RecentlyTouchedFile> = files.iter().collect();
    sorted.sort_by_key(|f| {
        if f.last_operation == TouchedOperation::Write {
            0
        } else {
            1
        }
    });
    for file in sorted {
        if !seen.insert(file.path.clone()) {
            continue;
        }
        ordered.push(file.clone());
    }
    ordered.truncate(max_files);
    ordered
}

/// Old `fenceFor`: a backtick fence longer than any run inside the content.
pub fn fence_for(content: &str) -> String {
    let mut longest = 0usize;
    let mut run = 0usize;
    for ch in content.chars() {
        if ch == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat((longest + 1).max(3))
}

/// Old `renderRestoredFiles`.
pub fn render_restored_files(
    files: &[RestorableFile],
    omitted: usize,
    max_total_chars: usize,
) -> Option<String> {
    if files.is_empty() && omitted == 0 {
        return None;
    }
    let mut parts: Vec<String> = vec![POST_COMPACTION_FILES_HEADING.to_string()];
    let mut used = POST_COMPACTION_FILES_HEADING.chars().count();
    let mut written = 0usize;
    for file in files {
        let fence = fence_for(&file.content);
        let block = format!(
            "### {}{}\n{fence}\n{}\n{fence}",
            file.path,
            if file.truncated { " (truncated)" } else { "" },
            file.content
        );
        if written > 0 && used + block.chars().count() > max_total_chars {
            break;
        }
        used += block.chars().count();
        parts.push(block);
        written += 1;
    }
    let not_shown = omitted + (files.len() - written);
    if not_shown > 0 {
        parts.push(format!("({not_shown} more file(s) not restored)"));
    }
    Some(parts.join("\n\n"))
}

/// Old `restoreRecentlyTouchedFiles`: read files through `read`, retry up to
/// `max_failures_per_path`, cap each file and the whole section.
pub fn restore_recently_touched_files(
    files: &[RecentlyTouchedFile],
    config: &RestorationConfig,
    mut read: impl FnMut(&str) -> Result<String, String>,
) -> RestoreResult {
    let mut failures: BTreeMap<String, usize> = BTreeMap::new();
    let selected = select_restorable_files(files, config.max_files * 2);
    let mut restored: Vec<RestorableFile> = Vec::new();
    let mut omitted = 0usize;
    for file in selected {
        if restored.len() >= config.max_files {
            omitted += 1;
            continue;
        }
        let mut attempts = 0usize;
        let mut content: Option<String> = None;
        while attempts < config.max_failures_per_path {
            attempts += 1;
            match read(&file.path) {
                Ok(text) => {
                    content = Some(text);
                    break;
                }
                Err(_) => {
                    *failures.entry(file.path.clone()).or_insert(0) += 1;
                }
            }
        }
        let Some(content) = content else {
            omitted += 1;
            continue;
        };
        let truncated = content.chars().count() > config.max_chars_per_file;
        let content = if truncated {
            content.chars().take(config.max_chars_per_file).collect()
        } else {
            content
        };
        restored.push(RestorableFile {
            path: file.path.clone(),
            content,
            truncated,
        });
    }
    let text = render_restored_files(&restored, omitted, config.max_total_chars);
    RestoreResult {
        files: restored,
        omitted,
        failures,
        text,
    }
}
