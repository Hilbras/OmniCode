//! `$OMNICODE_HOME/SYSTEM.md` override loading and rendering.

use std::path::{Path, PathBuf};

use crate::templates::{Vars, render};

/// Maximum SYSTEM.md byte size read into memory.
pub const MAX_BYTES: usize = 64 * 1024;

/// Path of the system prompt override for an OmniCode home.
pub fn path(home: &Path) -> PathBuf {
    home.join("SYSTEM.md")
}

/// Load the override template, if present and non-empty. Oversized files are
/// truncated on a byte boundary (lossy UTF-8, never panics).
pub fn load(home: &Path) -> Option<String> {
    let path = path(home);
    if !path.is_file() {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let mut text = if bytes.len() > MAX_BYTES {
        let mut t = String::from_utf8_lossy(&bytes[..MAX_BYTES]).into_owned();
        t.push_str("\n… [truncated]");
        t
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Render a SYSTEM.md template with the full prompt variable table.
pub fn render_template(template: &str, vars: &Vars) -> String {
    render(template, vars).trim().to_string()
}
