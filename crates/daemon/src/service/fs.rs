//! Filesystem access for the daemon (spec 0025e R42): listing, reading and
//! writing under the same [`PathPolicy`] the agent's tools use, so the daemon
//! never grants more than a tool call would — hard-deny patterns and
//! sensitive-file refusal included.

use std::path::{Path, PathBuf};

use omnicode_sdk::tools::sensitive::sensitive_refusal;
use omnicode_sdk::tools::{PathPolicy, PathVerdict};
use omnicode_sdk::workspace::additional_dirs_trusted;

use crate::error::{ApiError, ApiErrorCode};

/// Hard caps so one request cannot exhaust memory.
pub const MAX_LIST_ENTRIES: usize = 2000;
pub const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_WRITE_BYTES: usize = 2 * 1024 * 1024;

/// The policy a session's tools would run under: its workspace, the config
/// and trusted project extra roots, and `[permissions].hard_deny`.
pub fn policy_for(home: &Path, config: &omnicode_config::Config, work_dir: &Path) -> PathPolicy {
    let mut policy = PathPolicy::new(work_dir, home, &config.permissions.hard_deny);
    let extra = additional_dirs_trusted(config, work_dir, true);
    if !extra.is_empty() {
        policy = policy.with_additional_roots(extra);
    }
    policy
}

/// Is this session's workspace a directory that exists?
pub fn workspace_dir(work_dir: &str, home: &Path) -> PathBuf {
    if work_dir.trim().is_empty() {
        home.to_path_buf()
    } else {
        PathBuf::from(work_dir)
    }
}

/// Refuse everything outside the workspace, hard-denied or sensitive.
pub fn allowed(policy: &PathPolicy, raw: &str) -> Result<PathBuf, ApiError> {
    let resolved = policy.resolve(raw);
    if let Some(refusal) = sensitive_refusal(raw, &resolved) {
        return Err(ApiError::new(ApiErrorCode::ForbiddenPath, refusal)
            .with_details(serde_json::json!({ "path": raw, "verdict": "sensitive" })));
    }
    match policy.check(raw) {
        PathVerdict::Inside => Ok(resolved),
        PathVerdict::HardDenied => Err(ApiError::new(
            ApiErrorCode::ForbiddenPath,
            format!("\"{raw}\" is denied by [permissions].hard_deny"),
        )
        .with_details(serde_json::json!({ "path": raw, "verdict": "hard_denied" }))),
        PathVerdict::Sensitive => Err(ApiError::new(
            ApiErrorCode::ForbiddenPath,
            format!("\"{raw}\" matches a sensitive-file pattern"),
        )
        .with_details(serde_json::json!({ "path": raw, "verdict": "sensitive" }))),
        PathVerdict::Outside => Err(ApiError::new(
            ApiErrorCode::ForbiddenPath,
            format!("\"{raw}\" is outside the workspace"),
        )
        .with_details(serde_json::json!({ "path": raw, "verdict": "outside" }))),
    }
}

/// Relative, slash-separated path of `path` under `root` (absolute when not
/// under it).
pub fn display_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> (tempfile::TempDir, PathPolicy) {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = PathPolicy::new(dir.path(), dir.path(), &["**/*.secret".to_string()]);
        (dir, policy)
    }

    #[test]
    fn inside_paths_pass_and_outside_hard_denied_or_sensitive_are_refused() {
        let (dir, policy) = policy();
        std::fs::write(dir.path().join("ok.txt"), "hi").expect("write");
        assert!(allowed(&policy, "ok.txt").is_ok());
        let outside = allowed(&policy, "../escape.txt").expect_err("outside");
        assert_eq!(outside.code, ApiErrorCode::ForbiddenPath);
        std::fs::write(dir.path().join("a.secret"), "x").expect("write");
        let denied = allowed(&policy, "a.secret").expect_err("hard deny");
        assert!(denied.message.contains("hard_deny"), "{}", denied.message);
        std::fs::write(dir.path().join(".env"), "K=V").expect("write");
        let sensitive = allowed(&policy, ".env").expect_err("sensitive");
        assert_eq!(
            sensitive
                .details
                .as_ref()
                .and_then(|d| d["verdict"].as_str()),
            Some("sensitive")
        );
    }

    #[test]
    fn display_paths_are_relative_and_slash_separated() {
        let root = Path::new("/ws");
        assert_eq!(display_path(root, Path::new("/ws/a/b.txt")), "a/b.txt");
        assert_eq!(display_path(root, Path::new("/other/x")), "/other/x");
    }
}
