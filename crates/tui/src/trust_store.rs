//! Folder trust persistence (`<home>/trust.json`): a folder trusted once is
//! remembered across restarts (old `workspaceTrust` / `trustRecord`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const FILE: &str = "trust.json";

fn store_path(home: &Path) -> PathBuf {
    home.join(FILE)
}

/// Canonical, lexically normalized key for a workspace directory.
pub fn trust_key(work_dir: &Path) -> String {
    let resolved = std::fs::canonicalize(work_dir).unwrap_or_else(|_| {
        let mut out = PathBuf::new();
        for c in work_dir.components() {
            match c {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    out.pop();
                }
                other => out.push(other.as_os_str()),
            }
        }
        out
    });
    resolved.to_string_lossy().replace('\\', "/")
}

fn read_map(home: &Path) -> BTreeMap<String, u64> {
    let Ok(text) = std::fs::read_to_string(store_path(home)) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    if let Some(map) = value.get("trusted").and_then(|v| v.as_object()) {
        for (k, v) in map {
            let ts = v.as_u64().unwrap_or(0);
            out.insert(k.clone(), ts);
        }
    }
    out
}

fn write_map(home: &Path, map: &BTreeMap<String, u64>) -> Result<(), String> {
    let path = store_path(home);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let doc = serde_json::json!({ "version": 1, "trusted": map });
    let tmp = path.with_extension("json.tmp");
    std::fs::write(
        &tmp,
        serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// Whether `work_dir` was previously trusted for this OmniCode home.
pub fn is_trusted(home: &Path, work_dir: &Path) -> bool {
    read_map(home).contains_key(&trust_key(work_dir))
}

/// Remember `work_dir` as trusted (idempotent).
pub fn trust(home: &Path, work_dir: &Path) -> Result<(), String> {
    let mut map = read_map(home);
    let key = trust_key(work_dir);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    map.insert(key, now);
    write_map(home, &map)
}

/// What trusting `work_dir` would activate: existing project skill roots that
/// contain at least one `SKILL.md`, a project LSP config (which can name
/// server commands) and project-local additional workspace dirs.
pub fn disclosure_sources(state: &crate::state::AppState) -> Vec<String> {
    let roots = omnicode_sdk::skills::project_roots(&state.work_dir);
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for root in roots {
        if !root.path.is_dir() || !seen.insert(root.path.clone()) {
            continue;
        }
        let has_skill = std::fs::read_dir(&root.path)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| entry.path().join("SKILL.md").is_file());
        if has_skill {
            out.push(format!("Project skills: {}", root.path.display()));
        }
    }
    let lsp = state.work_dir.join(".omnicode").join("lsp.toml");
    if lsp.is_file() {
        out.push(format!(
            "Project LSP config: {} (runs the commands it defines)",
            lsp.display()
        ));
    }
    if let Ok(dirs) = omnicode_sdk::workspace::local_dirs(&state.work_dir)
        && !dirs.is_empty()
    {
        out.push(format!("Project additional dirs: {}", dirs.join(", ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trust_roundtrips_and_is_per_folder() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        assert!(!is_trusted(&home, &a));
        trust(&home, &a).unwrap();
        assert!(is_trusted(&home, &a));
        assert!(!is_trusted(&home, &b));
    }

    #[test]
    fn corrupt_store_reads_as_untrusted() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let a = dir.path().join("a");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&a).unwrap();
        std::fs::write(home.join("trust.json"), "not json").unwrap();
        assert!(!is_trusted(&home, &a));
    }
}
