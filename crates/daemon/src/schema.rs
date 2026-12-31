//! Contract artifacts for the daemon: the files `omnicode daemon schema`
//! writes or drift-checks. Generated files are never hand-edited.

use std::path::{Path, PathBuf};

/// Renders one generated file's full text.
pub type Render = fn() -> String;

pub const FILES: &[(&str, Render)] = &[
    ("openapi.json", openapi_text),
    ("asyncapi.json", asyncapi_text),
    ("client.ts", crate::typescript::client),
    ("client-http.ts", crate::typescript::client_http),
];

fn pretty(value: serde_json::Value) -> String {
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "null".into())
}

fn openapi_text() -> String {
    pretty(crate::openapi::document())
}

fn asyncapi_text() -> String {
    pretty(crate::asyncapi::document())
}

/// Every generated file as `(name, content)`.
pub fn generated() -> Vec<(&'static str, String)> {
    FILES
        .iter()
        .map(|(name, render)| (*name, render()))
        .collect()
}

/// Write (or only verify, with `check`) the artifacts under `dir`. Returns
/// the affected paths; a failed check names every stale or missing file.
pub fn write_or_check(dir: &Path, check: bool) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    let mut stale = Vec::new();
    for (name, content) in generated() {
        let path = dir.join(name);
        if check {
            let current = std::fs::read_to_string(&path).unwrap_or_default();
            if current != content {
                stale.push(name.to_string());
            }
        } else {
            std::fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
            std::fs::write(&path, content)
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
        paths.push(path);
    }
    if stale.is_empty() {
        return Ok(paths);
    }
    Err(format!(
        "stale generated contract files: {} (run `omnicode daemon schema --out {}`)",
        stale.join(", "),
        dir.display()
    ))
}
