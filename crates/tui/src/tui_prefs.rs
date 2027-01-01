//! `tui.toml` preferences (spec 0028): theme, external editor, notifications
//! and auto-update. Missing or malformed files fall back to defaults.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TuiPrefs {
    /// `dark`, `light` or a custom theme name.
    pub theme: Option<String>,
    /// External editor command (overrides `$VISUAL` / `$EDITOR`).
    pub editor: Option<String>,
    pub notifications: Option<bool>,
    pub auto_update: Option<bool>,
}

pub const TUI_PREFS_FILE: &str = "tui.toml";

impl TuiPrefs {
    /// Notifications default on (terminal bell at turn end).
    pub fn notifications_enabled(&self) -> bool {
        self.notifications.unwrap_or(true)
    }

    /// Auto-update preference (consumed by the W4 updater; default on).
    pub fn auto_update_enabled(&self) -> bool {
        self.auto_update.unwrap_or(true)
    }
}

pub fn path(home: &Path) -> PathBuf {
    home.join(TUI_PREFS_FILE)
}

/// Load `tui.toml`; a missing file yields defaults.
pub fn load(home: &Path) -> Result<TuiPrefs, String> {
    let file = path(home);
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(TuiPrefs::default());
        }
        Err(error) => return Err(format!("cannot read {}: {error}", file.display())),
    };
    toml::from_str(&text).map_err(|error| format!("invalid {}: {error}", file.display()))
}

/// Persist `tui.toml` atomically (0600 temp + rename).
/// Terminal bell at turn completion when `notifications` is enabled and
/// stdout is a real terminal.
pub fn bell_on_turn_end(home: &Path) {
    use std::io::{IsTerminal, Write};
    if !std::io::stdout().is_terminal() {
        return;
    }
    if load(home)
        .map(|prefs| prefs.notifications_enabled())
        .unwrap_or(true)
    {
        let _ = std::io::stdout().write_all(b"\x07");
        let _ = std::io::stdout().flush();
    }
}

pub fn save(home: &Path, prefs: &TuiPrefs) -> Result<(), String> {
    let file = path(home);
    let text = toml::to_string_pretty(prefs).map_err(|error| error.to_string())?;
    let tmp = home.join(format!(".tui-{}.tmp", std::process::id()));
    std::fs::create_dir_all(home).map_err(|error| error.to_string())?;
    std::fs::write(&tmp, text).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &file).map_err(|error| error.to_string())
}
