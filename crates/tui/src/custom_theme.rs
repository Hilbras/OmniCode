//! Custom terminal UI theme file (`<home>/themes/custom.toml`, spec 0028b).
//!
//! Every field is a semantic color token matching `theme::Palette`; omitted
//! tokens fall back to the dark palette. Colors are `#RRGGBB` hex strings.

use std::path::{Path, PathBuf};

use ratatui::style::Color;
use serde::Deserialize;

use crate::theme::Palette;

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct CustomTheme {
    primary: Option<String>,
    accent: Option<String>,
    text: Option<String>,
    text_strong: Option<String>,
    text_dim: Option<String>,
    text_muted: Option<String>,
    border: Option<String>,
    border_focus: Option<String>,
    success: Option<String>,
    warning: Option<String>,
    error: Option<String>,
    shell_mode: Option<String>,
    role_user: Option<String>,
}

pub fn path(home: &Path) -> PathBuf {
    home.join("themes").join("custom.toml")
}

/// Starter custom theme file using the semantic dark palette tokens.
pub const TEMPLATE: &str = r##"# OmniCode custom TUI theme (semantic palette tokens).
# Colors are #RRGGBB. Omitted tokens fall back to the dark palette.
primary = "#f9d06a"
accent = "#e8a857"
text = "#e0e0e0"
text_strong = "#f5f5f5"
text_dim = "#888888"
text_muted = "#6b6b6b"
border = "#b8934e"
border_focus = "#f97316"
success = "#4ec87e"
warning = "#f97316"
error = "#e85454"
shell_mode = "#bd93f9"
role_user = "#ffa53d"
"##;

/// Parse a custom theme TOML document into a palette (dark defaults + overrides).
pub fn parse(text: &str) -> Result<Palette, String> {
    let theme: CustomTheme = toml::from_str(text).map_err(|error| error.to_string())?;
    let mut palette = Palette::dark();
    apply(&mut palette.primary, theme.primary.as_deref(), "primary")?;
    apply(&mut palette.accent, theme.accent.as_deref(), "accent")?;
    apply(&mut palette.text, theme.text.as_deref(), "text")?;
    apply(
        &mut palette.text_strong,
        theme.text_strong.as_deref(),
        "text_strong",
    )?;
    apply(&mut palette.text_dim, theme.text_dim.as_deref(), "text_dim")?;
    apply(
        &mut palette.text_muted,
        theme.text_muted.as_deref(),
        "text_muted",
    )?;
    apply(&mut palette.border, theme.border.as_deref(), "border")?;
    apply(
        &mut palette.border_focus,
        theme.border_focus.as_deref(),
        "border_focus",
    )?;
    apply(&mut palette.success, theme.success.as_deref(), "success")?;
    apply(&mut palette.warning, theme.warning.as_deref(), "warning")?;
    apply(&mut palette.error, theme.error.as_deref(), "error")?;
    apply(
        &mut palette.shell_mode,
        theme.shell_mode.as_deref(),
        "shell_mode",
    )?;
    apply(
        &mut palette.role_user,
        theme.role_user.as_deref(),
        "role_user",
    )?;
    Ok(palette)
}

fn apply(slot: &mut Color, value: Option<&str>, token: &str) -> Result<(), String> {
    if let Some(raw) = value {
        *slot = parse_color(raw).map_err(|error| format!("{token}: {error}"))?;
    }
    Ok(())
}

/// Parse `#RRGGBB` or `#RGB` into an RGB color.
pub fn parse_color(raw: &str) -> Result<Color, String> {
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    let expanded = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => hex.to_string(),
        _ => return Err(format!("invalid color \"{raw}\" (expected #RRGGBB)")),
    };
    let parse = |range: std::ops::Range<usize>| {
        u8::from_str_radix(&expanded[range], 16)
            .map_err(|_| format!("invalid color \"{raw}\" (expected #RRGGBB)"))
    };
    Ok(Color::Rgb(parse(0..2)?, parse(2..4)?, parse(4..6)?))
}

/// Load `<home>/themes/custom.toml` as a palette.
pub fn load(home: &Path) -> Result<Palette, String> {
    let file = path(home);
    let text = std::fs::read_to_string(&file).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            format!(
                "No custom theme found at {}. Run /custom-theme to create one.",
                file.display()
            )
        } else {
            format!("Cannot read {}: {error}", file.display())
        }
    })?;
    parse(&text)
}

/// Write the starter template to `<home>/themes/custom.toml` if missing.
pub fn ensure_template(home: &Path) -> Result<PathBuf, String> {
    let file = path(home);
    if !file.exists() {
        write_template(home)?;
    }
    Ok(file)
}

/// Overwrite `<home>/themes/custom.toml` with the starter template.
pub fn write_template(home: &Path) -> Result<PathBuf, String> {
    let file = path(home);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(&file, TEMPLATE).map_err(|error| error.to_string())?;
    Ok(file)
}
