//! Path policy: workspace boundary, sensitive-file patterns, and hard-deny globs.
//!
//! Shared by the agent loop (permission decisions) and the builtin tools
//! (fail-closed execution guard). Patterns come from
//! `[permissions].hard_deny`; sensitive-file names mirror the reference engine
//! (`isSensitiveFile` in `tool/path-access.ts`) plus OmniCode's own secret
//! stores (`.omnicode/credentials.json`, `.omnicode/mcp.json`).

use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobMatcher};

pub use crate::path_resolve::{canonicalize_lenient, normalize_lexical};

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
    additional_roots: Vec<PathBuf>,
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
        // Canonicalize home too so `~` patterns and resolved paths agree when
        // $HOME itself traverses a symlink.
        let home = canonicalize_lenient(&home.into());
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
            additional_roots: Vec::new(),
            home,
            hard_deny: compiled,
        }
    }

    /// Add extra workspace roots (from `/add-dir` / `[workspace]
    /// additional_dirs`); files under these roots count as inside the
    /// workspace.
    pub fn with_additional_roots(mut self, roots: impl IntoIterator<Item = PathBuf>) -> Self {
        for root in roots {
            let canonical = canonicalize_lenient(&root);
            if self.is_unsafe_extra_root(&canonical) {
                continue;
            }
            if !self.additional_roots.contains(&canonical) {
                self.additional_roots.push(canonical);
            }
        }
        self
    }

    /// Reject filesystem roots, home and its ancestors, and ancestors of the
    /// workspace: widening the boundary that far disables outside-write checks.
    fn is_unsafe_extra_root(&self, root: &Path) -> bool {
        root.parent().is_none()
            || self.home.starts_with(root)
            || (root != self.canonical_root && self.canonical_root.starts_with(root))
    }

    /// Additional workspace roots currently allowed.
    pub fn additional_roots(&self) -> &[PathBuf] {
        &self.additional_roots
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

    /// Whether a resolved path is inside the workspace or an additional root.
    pub fn is_within(&self, path: &Path) -> bool {
        path.starts_with(&self.canonical_root)
            || path.starts_with(&self.workspace_root)
            || self
                .additional_roots
                .iter()
                .any(|root| path.starts_with(root))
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

    /// The first shell word that resolves to a hard-denied path, if any.
    pub fn command_hard_denied(&self, command: &str) -> Option<String> {
        crate::path_commands::command_hard_denied(self, command)
    }

    /// Whether a shell command mentions a sensitive file path.
    pub fn command_touches_sensitive(&self, command: &str) -> bool {
        crate::path_commands::command_touches_sensitive(self, command)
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

/// Whether `path` is inside `root` (both already canonical/absolute).
pub fn is_within(root: &Path, path: &Path) -> bool {
    path.starts_with(root)
}

/// Whether a path matches the shared sensitive-file pattern set.
pub fn is_sensitive_file(path: &Path) -> bool {
    crate::sensitive::is_sensitive_file(path)
}

/// Permission actions whose resources are file paths and therefore follow the
/// case-aware path matching rules.
pub const PATH_ACTIONS: [&str; 3] = ["external_directory", "read", "edit"];

/// Whether an action is a path action (`read`, `edit`, `external_directory`).
pub fn is_path_action(action: &str) -> bool {
    PATH_ACTIONS.contains(&action)
}

/// Split a namespace-prefixed path (`machine:/x`, `wrk_abc:/x`, `local:C:/x`)
/// into its prefix and tail. Plain drive letters (`C:/x`) are not namespaces.
pub fn path_namespace(resource: &str) -> Option<(&str, &str)> {
    let (prefix, rest) = resource.split_once(':')?;
    if prefix.len() <= 1 || rest.is_empty() {
        return None;
    }
    if !prefix
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
    {
        return None;
    }
    Some((prefix, rest))
}

/// Workspace sandbox ids (`wrk_...`) keep POSIX case-sensitivity on every host.
pub fn is_workspace_sandbox_id(prefix: &str) -> bool {
    prefix.starts_with("wrk_")
}

/// Windows-style absolute path prefix: drive (`C:/` or `C:\`) or UNC (`//` or `\\`).
pub fn is_windows_path_rest(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\');
    drive || rest.starts_with("//") || rest.starts_with("\\\\")
}

/// Whether a resource (or its namespace tail) is a Windows path that ignores
/// case on every host.
pub fn is_windows_path_like(resource: &str) -> bool {
    if is_windows_path_rest(resource) {
        return true;
    }
    path_namespace(resource).is_some_and(|(_, rest)| is_windows_path_rest(rest))
}

/// Tail after a machine namespace that can carry an OS case-sensitivity
/// hint: POSIX absolute (`/x`, not `//x`), `~`, a Windows path, a single
/// backslash, or the literal `*` wildcard.
pub fn is_machine_path_rest(rest: &str) -> bool {
    if rest == "*" {
        return true;
    }
    if let Some(after) = rest.strip_prefix('/') {
        return !after.starts_with('/');
    }
    rest.starts_with('~') || is_windows_path_rest(rest) || rest.starts_with('\\')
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

    #[test]
    fn quoting_and_home_expansion_do_not_hide_hard_denied_paths() {
        let p = policy();
        assert_eq!(
            p.command_hard_denied("cat ~/.ss''h/id_rsa"),
            Some("~/.ssh/id_rsa".to_string())
        );
        assert_eq!(
            p.command_hard_denied("cat \"$HOME/.aws/credentials\""),
            Some("/home/u/.aws/credentials".to_string())
        );
        assert_eq!(
            p.command_hard_denied("cat ${HOME}/.ssh/id_ed25519"),
            Some("/home/u/.ssh/id_ed25519".to_string())
        );
    }

    #[test]
    fn additional_roots_reject_broad_roots() {
        let p = policy().with_additional_roots(vec![
            PathBuf::from("/"),
            PathBuf::from("/home"),
            PathBuf::from("/home/u"),
            PathBuf::from("/data/shared"),
        ]);
        assert_eq!(p.additional_roots(), &[PathBuf::from("/data/shared")]);
        assert_eq!(p.check("/data/shared/x"), PathVerdict::Inside);
    }
}
