//! Path normalization helpers shared by the path policy and tools.

use std::path::{Component, Path, PathBuf};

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

/// Canonicalize as much of the path as resolves, following symlinks at the
/// final components too (including dangling links, whose target may not exist
/// yet). Bounded to avoid symlink cycles; unresolved tails stay lexical.
pub fn canonicalize_lenient(path: &Path) -> PathBuf {
    let mut current = normalize_lexical(path);
    for _ in 0..40 {
        if let Ok(canon) = std::fs::canonicalize(&current) {
            return canon;
        }
        let mut tail: Vec<std::ffi::OsString> = Vec::new();
        let mut cursor = current.as_path();
        let mut base: Option<PathBuf> = None;
        while let Some(parent) = cursor.parent() {
            if let Some(name) = cursor.file_name() {
                tail.push(name.to_os_string());
            }
            if let Ok(canon) = std::fs::canonicalize(parent) {
                base = Some(canon);
                break;
            }
            cursor = parent;
        }
        let Some(mut out) = base else {
            return normalize_lexical(&current);
        };
        let mut expanded: Option<PathBuf> = None;
        while let Some(part) = tail.pop() {
            out.push(&part);
            if let Ok(meta) = std::fs::symlink_metadata(&out)
                && meta.file_type().is_symlink()
            {
                let Ok(target) = std::fs::read_link(&out) else {
                    break;
                };
                let mut next = if target.is_absolute() {
                    target
                } else {
                    out.parent().map(|p| p.join(&target)).unwrap_or(target)
                };
                for rest in tail.iter().rev() {
                    next.push(rest);
                }
                expanded = Some(normalize_lexical(&next));
                break;
            }
        }
        match expanded {
            Some(next) if next != current => current = next,
            _ => return normalize_lexical(&out),
        }
    }
    normalize_lexical(&current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_dangling_symlink_target() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("link");
        let target = dir.path().join("outside-target");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).unwrap();
        #[cfg(not(unix))]
        return;
        assert_eq!(canonicalize_lenient(&link), target);
    }
}
