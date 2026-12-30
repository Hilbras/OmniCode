//! Locate the `omnicode-sandbox-exec` helper binary.

use std::path::PathBuf;

pub const HELPER_BINARY: &str = "omnicode-sandbox-exec";
pub const HELPER_ENV: &str = "OMNICODE_SANDBOX_HELPER";
/// Fixed path where the helper binary is bind-mounted inside the sandbox.
pub const HELPER_SANDBOX_PATH: &str = "/omnicode-sandbox-exec";

fn is_executable(path: &PathBuf) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Resolve the helper: explicit `OMNICODE_SANDBOX_HELPER`, then next to the
/// current executable (and its parent, for `target/debug/deps` test binaries),
/// then `PATH`.
pub fn resolve_helper_path() -> Option<PathBuf> {
    if let Some(value) = std::env::var_os(HELPER_ENV) {
        let path = PathBuf::from(value);
        return is_executable(&path).then_some(path);
    }
    if let Ok(exe) = std::env::current_exe() {
        // Check the executable's directory and a few ancestors: test binaries
        // can live in target/debug/deps or build/<pkg>/<hash>/out, while the
        // helper sits in target/debug.
        for ancestor in exe.ancestors().skip(1).take(6) {
            let candidate = ancestor.join(HELPER_BINARY);
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join(HELPER_BINARY);
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}
