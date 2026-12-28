//! Managed spill storage for truncated tool output (content-addressed files).

use std::fs;
use std::path::Path;

use crate::contract::Spill;

/// Write `output` under `root/<blake3>` and return its metadata. Errors are
/// explicit so callers can surface an operational failure instead of silently
/// losing output.
pub fn write_spill(output: &str, root: &Path) -> Result<Spill, String> {
    let bytes = output.as_bytes();
    let hash = blake3::hash(bytes).to_hex().to_string();
    let path = root.join(&hash);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create spill dir: {e}"))?;
    }
    if !path.exists() {
        fs::write(&path, bytes).map_err(|e| format!("write spill file: {e}"))?;
    }
    Ok(Spill {
        path: path.display().to_string(),
        total_chars: output.chars().count(),
        hash,
    })
}

/// Read a spill file back as UTF-8 text.
pub fn read_spill(spill: &Spill) -> Result<String, String> {
    fs::read_to_string(&spill.path).map_err(|e| format!("read spill file: {e}"))
}

/// Default managed spill root for a home directory.
pub fn default_root(home: &Path) -> std::path::PathBuf {
    home.join("tool-spills")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_reads_content_addressed_spill() {
        let dir = tempfile::tempdir().unwrap();
        let spill = write_spill("hello spill", dir.path()).unwrap();
        assert_eq!(spill.hash.len(), 64);
        assert_eq!(read_spill(&spill).unwrap(), "hello spill");
        assert_eq!(write_spill("hello spill", dir.path()).unwrap(), spill);
    }

    #[test]
    fn write_failure_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("file");
        fs::write(&blocker, "x").unwrap();
        let err = write_spill("content", &blocker).unwrap_err();
        assert!(err.contains("spill"), "{err}");
    }
}
