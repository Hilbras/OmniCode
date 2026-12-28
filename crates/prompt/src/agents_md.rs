//! AGENTS.md discovery and rendering.
//!
//! Walks from `cwd` upward to the nearest `.git` root (inclusive); when no git
//! root exists only `cwd` is inspected (never the whole filesystem). Files are
//! rendered root-first as project-supplied reference data with byte caps.

use std::path::{Path, PathBuf};

use crate::templates::{Vars, render};

const TEMPLATE: &str = include_str!("text/project.md");

/// Per-file byte cap (old AGENTS.md budget).
pub const MAX_FILE_BYTES: usize = 32 * 1024;
/// Total byte cap across all discovered files.
pub const MAX_TOTAL_BYTES: usize = 64 * 1024;

/// One discovered AGENTS.md file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentsMdFile {
    pub path: PathBuf,
    pub content: String,
    pub truncated: bool,
    pub hash: String,
}

/// Result of AGENTS.md discovery.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentsMd {
    pub files: Vec<AgentsMdFile>,
    pub truncated_total: bool,
}

impl AgentsMd {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// Discover applicable AGENTS.md files for `cwd`.
pub fn discover(cwd: &Path) -> AgentsMd {
    let mut files = Vec::new();
    let mut remaining = MAX_TOTAL_BYTES;
    let mut truncated_total = false;
    let dirs = candidate_dirs(cwd);
    for (index, dir) in dirs.iter().enumerate() {
        let path = dir.join("AGENTS.md");
        if !path.is_file() {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let hash = blake3::hash(&bytes).to_hex().to_string();
        let mut truncated = false;
        let mut slice = bytes.as_slice();
        if slice.len() > MAX_FILE_BYTES {
            slice = &slice[..MAX_FILE_BYTES];
            truncated = true;
        }
        if slice.len() > remaining {
            slice = &slice[..remaining];
            truncated = true;
            truncated_total = true;
            remaining = 0;
        } else {
            remaining -= slice.len();
        }
        let mut content = String::from_utf8_lossy(slice).into_owned();
        if truncated {
            content.push_str("\n… [truncated]");
        }
        files.push(AgentsMdFile {
            path,
            content,
            truncated,
            hash,
        });
        if remaining == 0 {
            // Any later applicable file could not be included.
            if dirs[index + 1..]
                .iter()
                .any(|d| d.join("AGENTS.md").is_file())
            {
                truncated_total = true;
            }
            break;
        }
    }
    AgentsMd {
        files,
        truncated_total,
    }
}

/// Directories to inspect, root-first. `cwd`'s ancestors up to and including
/// the nearest directory containing `.git`; otherwise just `cwd`.
pub fn candidate_dirs(cwd: &Path) -> Vec<PathBuf> {
    let ancestors: Vec<&Path> = cwd.ancestors().collect();
    let git_root = ancestors.iter().position(|dir| dir.join(".git").exists());
    match git_root {
        Some(index) => ancestors[..=index]
            .iter()
            .rev()
            .map(|p| p.to_path_buf())
            .collect(),
        None => vec![cwd.to_path_buf()],
    }
}

/// Render the project-information section; empty when no files were found.
pub fn render_section(agents: &AgentsMd) -> String {
    if agents.files.is_empty() {
        return String::new();
    }
    let mut body = String::new();
    for (index, file) in agents.files.iter().enumerate() {
        if index > 0 {
            body.push_str("\n\n");
        }
        body.push_str(&format!(
            "### {}\n\n{}",
            file.path.display(),
            file.content.trim_end()
        ));
    }
    let mut vars = Vars::new();
    vars.insert("agents_md".to_string(), body);
    render(TEMPLATE, &vars).trim().to_string()
}
