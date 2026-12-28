//! Sandbox path validation: normalization, containment, lexical resolution
//! (old `Kaos/src/sandbox/paths.ts`).

use std::path::{Component, Path, PathBuf};

use crate::types::{SandboxError, SandboxPolicy};

/// Whether a raw path carries NUL or newline characters (unsafe as a bwrap arg).
pub fn has_unsafe_path_character(path: &str) -> bool {
    path.contains('\0') || path.contains('\n') || path.contains('\r')
}

/// Strip trailing separators, keeping a single `/` for root.
fn strip_trailing_separator(path: &str) -> String {
    let mut out = path.to_string();
    while out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

/// Normalize a path lexically (resolve `.` and `..` without touching the fs).
pub fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push("/"),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() && !out.has_root() {
                    out.push("..");
                }
            }
            Component::Normal(part) => out.push(part),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

/// Normalize a sandbox root: absolute, not `/`, no unsafe characters.
pub fn normalize_sandbox_root(root: &str) -> Result<String, SandboxError> {
    if root.is_empty() || has_unsafe_path_character(root) {
        return Err(SandboxError::InvalidRequest(
            "sandbox root must be a non-empty path without NUL or newline characters".into(),
        ));
    }
    let normalized =
        strip_trailing_separator(&normalize_lexical(Path::new(root)).to_string_lossy());
    if !normalized.starts_with('/') || normalized == "/" {
        return Err(SandboxError::InvalidRequest(format!(
            "sandbox root must be an absolute path other than \"/\": {root}"
        )));
    }
    Ok(normalized)
}

/// Normalize one mount path (absolute, not `/`, no unsafe characters).
pub fn normalize_mount_path(value: &str, label: &str) -> Result<String, SandboxError> {
    if value.is_empty() || has_unsafe_path_character(value) {
        return Err(SandboxError::InvalidRequest(format!(
            "{label} must be a non-empty path without NUL or newline characters"
        )));
    }
    let normalized =
        strip_trailing_separator(&normalize_lexical(Path::new(value)).to_string_lossy());
    if !normalized.starts_with('/') {
        return Err(SandboxError::InvalidRequest(format!(
            "{label} must be an absolute path: {value}"
        )));
    }
    if normalized == "/" {
        return Err(SandboxError::InvalidRequest(format!(
            "{label} must not bind the filesystem root: /"
        )));
    }
    Ok(normalized)
}

/// Whether `candidate` is `root` or inside it (both normalized).
pub fn is_contained(root: &str, candidate: &str) -> bool {
    let root = strip_trailing_separator(root);
    let candidate = strip_trailing_separator(candidate);
    if root == "/" {
        return candidate.starts_with('/');
    }
    candidate == root || candidate.starts_with(&format!("{root}/"))
}

/// Resolve `requested` against the workspace root; reject escapes.
pub fn resolve_sandbox_path(root: &str, requested: &str) -> Result<String, SandboxError> {
    if requested.is_empty() || requested.len() > 4096 {
        return Err(SandboxError::InvalidRequest(
            "sandbox path must be a non-empty string of at most 4096 characters".into(),
        ));
    }
    if has_unsafe_path_character(requested) {
        return Err(SandboxError::InvalidRequest(
            "sandbox path must not contain NUL or newline characters".into(),
        ));
    }
    let candidate = if requested.starts_with('/') {
        normalize_lexical(Path::new(requested))
    } else {
        normalize_lexical(&Path::new(root).join(requested))
    };
    let candidate = strip_trailing_separator(&candidate.to_string_lossy());
    if !is_contained(root, &candidate) {
        return Err(SandboxError::PathEscape(format!(
            "path escapes the sandbox root: {requested}"
        )));
    }
    Ok(candidate)
}

/// Resolve the plan's workspace + cwd from a policy (validates both).
pub fn resolve_plan_paths(policy: &SandboxPolicy) -> Result<(String, String), SandboxError> {
    let workspace = normalize_sandbox_root(&policy.workspace.to_string_lossy())?;
    let requested = policy.cwd.to_string_lossy();
    let cwd = resolve_sandbox_path(&workspace, &requested)?;
    Ok((workspace, cwd))
}
