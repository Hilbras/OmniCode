//! Path policy: workspace boundary, sensitive-file patterns, and hard-deny globs.
//!
//! Shared by the agent loop (permission decisions) and the builtin tools
//! (fail-closed execution guard). Patterns come from
//! `[permissions].hard_deny`; sensitive-file names mirror the reference engine
//! (`isSensitiveFile` in `tool/path-access.ts`) plus OmniCode's own secret
//! stores (`.omnicode/credentials.json`, `.omnicode/mcp.json`).

use std::path::{Component, Path, PathBuf};

use globset::{GlobBuilder, GlobMatcher};

/// Result of evaluating a path against the policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathVerdict {
    Inside,
    Outside,
    Sensitive,
    HardDenied,
}

/// A resolved, policy-checked path policy for one workspace.
#[derive(Debug, Clone)]
pub struct PathPolicy {
    workspace_root: PathBuf,
    canonical_root: PathBuf,
    home: PathBuf,
    hard_deny: Vec<(String, GlobMatcher)>,
}

impl PathPolicy {
    /// Build a policy. `hard_deny` patterns may start with `~`.
    pub fn new(
        workspace_root: impl Into<PathBuf>,
        home: impl Into<PathBuf>,
        hard_deny: &[String],
    ) -> Self {
        let workspace_root = workspace_root.into();
        let canonical_root = canonicalize_lenient(&workspace_root);
        let home = home.into();
        let mut compiled = Vec::new();
        for raw in hard_deny {
            let pattern = expand_home(raw, &home);
            let pattern = pattern.to_string_lossy().replace('\\', "/");
            if let Ok(glob) = GlobBuilder::new(&pattern).literal_separator(false).build() {
                compiled.push((pattern, glob.compile_matcher()));
            }
        }
        Self {
            workspace_root,
            canonical_root,
            home,
            hard_deny: compiled,
        }
    }

    /// Build from the `HOME` env var (falling back to `/`).
    pub fn from_env(workspace_root: impl Into<PathBuf>, hard_deny: &[String]) -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        Self::new(workspace_root, home, hard_deny)
    }

    pub fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Resolve a raw path to an absolute, `~`-expanded, symlink-resolved path.
    pub fn resolve(&self, path: &str) -> PathBuf {
        let expanded = expand_home(path, &self.home);
        let absolute = if expanded.is_absolute() {
            expanded
        } else {
            self.workspace_root.join(expanded)
        };
        canonicalize_lenient(&absolute)
    }

    /// Classify a raw path. Hard-deny wins over everything.
    pub fn check(&self, path: &str) -> PathVerdict {
        let lexical = self.lexical(path);
        let resolved = self.resolve(path);
        if self.is_hard_denied(&resolved) || self.is_hard_denied(&lexical) {
            PathVerdict::HardDenied
        } else if is_sensitive_file(&resolved) || is_sensitive_file(&lexical) {
            PathVerdict::Sensitive
        } else if self.is_within(&resolved) {
            // Symlink-resolved path decides containment: a workspace symlink
            // pointing outside must be Outside even though the lexical path is
            // inside.
            PathVerdict::Inside
        } else {
            PathVerdict::Outside
        }
    }

    /// Whether a resolved path is inside the workspace.
    pub fn is_within(&self, path: &Path) -> bool {
        path.starts_with(&self.canonical_root) || path.starts_with(&self.workspace_root)
    }

    /// Match hard-deny globs against a resolved path (absolute and home-relative).
    pub fn is_hard_denied(&self, path: &Path) -> bool {
        if self.hard_deny.is_empty() {
            return false;
        }
        let text = path.to_string_lossy().replace('\\', "/");
        let rel = path
            .strip_prefix(&self.home)
            .ok()
            .map(|p| p.to_string_lossy().replace('\\', "/"));
        self.hard_deny
            .iter()
            .any(|(_, glob)| glob.is_match(&text) || rel.as_ref().is_some_and(|r| glob.is_match(r)))
    }

    /// Sensitive-file check for a resolved path.
    pub fn is_sensitive(&self, path: &Path) -> bool {
        is_sensitive_file(path)
    }

    /// The first shell token that resolves to a hard-denied path, if any.
    pub fn command_hard_denied(&self, command: &str) -> Option<String> {
        for token in shell_tokens(command) {
            if !looks_like_path(token) {
                continue;
            }
            if self.is_hard_denied(&self.resolve(token)) {
                return Some(token.to_string());
            }
        }
        None
    }

    /// Whether a shell command mentions a sensitive file token.
    pub fn command_touches_sensitive(&self, command: &str) -> bool {
        shell_tokens(command)
            .any(|token| looks_like_path(token) && is_sensitive_file(&self.resolve(token)))
    }

    /// Lexical (non-symlink-resolved) absolute form, for pre-existence checks.
    fn lexical(&self, path: &str) -> PathBuf {
        let expanded = expand_home(path, &self.home);
        let absolute = if expanded.is_absolute() {
            expanded
        } else {
            self.workspace_root.join(expanded)
        };
        normalize_lexical(&absolute)
    }
}

/// Expand a leading `~` against `home` (only `~` and `~/...`).
pub fn expand_home(path: &str, home: &Path) -> PathBuf {
    if path == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return home.join(rest);
    }
    PathBuf::from(path)
}

/// Remove `.` and resolve `..` lexically (no filesystem access).
pub fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() && !path.is_absolute() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

/// Canonicalize as much of the path as exists, then re-append the rest.
pub fn canonicalize_lenient(path: &Path) -> PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    let normalized = normalize_lexical(path);
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = normalized.as_path();
    while let Some(parent) = cursor.parent() {
        if let Some(name) = cursor.file_name() {
            tail.push(name.to_os_string());
        }
        if let Ok(canon) = std::fs::canonicalize(parent) {
            let mut out = canon;
            for part in tail.iter().rev() {
                out.push(part);
            }
            return normalize_lexical(&out);
        }
        cursor = parent;
    }
    normalized
}

/// Whether `path` is inside `root` (both already canonical/absolute).
pub fn is_within(root: &Path, path: &Path) -> bool {
    path.starts_with(root)
}

/// Whether a path matches the shared sensitive-file pattern set.
pub fn is_sensitive_file(path: &Path) -> bool {
    crate::sensitive::is_sensitive_file(path)
}

fn shell_tokens(command: &str) -> impl Iterator<Item = &str> {
    command
        .split(|c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    ';' | '|' | '&' | '<' | '>' | '(' | ')' | '`' | '"' | '\'' | '\\'
                )
        })
        .filter(|t| !t.is_empty())
}

fn looks_like_path(token: &str) -> bool {
    token.starts_with('~')
        || token.starts_with('/')
        || token.starts_with('.')
        || token.contains('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> PathPolicy {
        PathPolicy::new(
            "/ws",
            "/home/u",
            &[
                "~/.ssh/**".into(),
                "~/.aws/**".into(),
                "**/.env".into(),
                "**/.env.*".into(),
            ],
        )
    }

    #[test]
    fn sensitive_basename_table() {
        assert!(is_sensitive_file(Path::new("/x/.env")));
        assert!(is_sensitive_file(Path::new("/x/.env.local")));
        assert!(!is_sensitive_file(Path::new("/x/.env.example")));
        assert!(is_sensitive_file(Path::new("/x/id_rsa")));
        assert!(is_sensitive_file(Path::new("/x/id_rsa.bak")));
        assert!(!is_sensitive_file(Path::new("/x/id_rsa.pub")));
        assert!(is_sensitive_file(Path::new("/home/u/.aws/credentials")));
        assert!(is_sensitive_file(Path::new(
            "/home/u/.omnicode/credentials.json"
        )));
        assert!(!is_sensitive_file(Path::new("/ws/src/main.rs")));
    }

    #[test]
    fn hard_deny_globs_match_absolute_and_relative() {
        let p = policy();
        assert!(p.is_hard_denied(Path::new("/home/u/.ssh/id_rsa")));
        assert!(p.is_hard_denied(Path::new("/ws/.env")));
        assert!(p.is_hard_denied(Path::new("/ws/sub/.env.local")));
        assert!(!p.is_hard_denied(Path::new("/ws/README.md")));
    }

    #[test]
    fn check_classifies_hard_deny_sensitive_inside_outside() {
        let p = policy();
        assert_eq!(p.check(".env"), PathVerdict::HardDenied);
        assert_eq!(p.check("~/.ssh/id_rsa"), PathVerdict::HardDenied);
        assert_eq!(p.check("/home/u/project/id_rsa"), PathVerdict::Sensitive);
        assert_eq!(p.check("src/main.rs"), PathVerdict::Inside);
        assert_eq!(p.check("/etc/hosts"), PathVerdict::Outside);
    }

    #[test]
    fn resolve_expands_home_and_normalizes_parents() {
        let p = policy();
        assert_eq!(p.resolve("~/a/../b"), PathBuf::from("/home/u/b"));
        assert_eq!(p.resolve("a/../b"), PathBuf::from("/ws/b"));
    }

    #[test]
    fn command_hard_denied_finds_tokens() {
        let p = policy();
        assert_eq!(
            p.command_hard_denied("cat ~/.ssh/id_rsa; echo hi"),
            Some("~/.ssh/id_rsa".to_string())
        );
        assert_eq!(p.command_hard_denied("echo hello"), None);
        assert!(p.command_touches_sensitive("cat /home/u/x/id_rsa"));
    }
}
