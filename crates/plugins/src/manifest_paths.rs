//! Manifest path resolution and containment checks.

use std::path::{Path, PathBuf};

use omnicode_mcp::config::ServerConfig;

use crate::error::{PluginError, Result};
use crate::limits::{MAX_INSTRUCTION_BYTES, MAX_INSTRUCTION_FILES};

pub(crate) fn canonical_or_owned(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Resolve a `./` relative path and ensure it stays inside the plugin root.
pub fn safe_relative_path(
    plugin: &str,
    manifest: &Path,
    root: &Path,
    field: &str,
    raw: &str,
) -> Result<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(PluginError::field(
            plugin,
            manifest,
            field,
            "path must not be empty",
        ));
    }
    if !(raw == "." || raw.starts_with("./")) {
        return Err(PluginError::field(
            plugin,
            manifest,
            field,
            format!("path must be relative to the plugin root and start with './' (got '{raw}')"),
        ));
    }
    let joined = root.join(raw.trim_start_matches("./"));
    let canonical = std::fs::canonicalize(&joined).map_err(|e| {
        PluginError::field(
            plugin,
            manifest,
            field,
            format!("path '{raw}' does not exist: {e}"),
        )
    })?;
    if !canonical.starts_with(root) {
        return Err(PluginError::field(
            plugin,
            manifest,
            field,
            format!("path '{raw}' escapes the plugin root"),
        ));
    }
    Ok(canonical)
}

pub(crate) fn ensure_inside(
    plugin: &str,
    manifest: &Path,
    root: &Path,
    field: &str,
    raw: &str,
) -> Result<()> {
    safe_relative_path(plugin, manifest, root, field, raw).map(|_| ())
}

pub(crate) fn resolve_dirs(
    plugin: &str,
    manifest: &Path,
    root: &Path,
    field: &str,
    raw: &[String],
    default_rel: &str,
) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if raw.is_empty() {
        let default = root.join(default_rel.trim_start_matches("./"));
        if default.is_dir() {
            out.push(canonical_or_owned(&default));
        }
        return Ok(out);
    }
    for (index, entry) in raw.iter().enumerate() {
        let path = safe_relative_path(plugin, manifest, root, &format!("{field}[{index}]"), entry)?;
        if !path.is_dir() {
            return Err(PluginError::field(
                plugin,
                manifest,
                format!("{field}[{index}]"),
                format!("'{entry}' is not a directory"),
            ));
        }
        out.push(path);
    }
    Ok(out)
}

pub(crate) fn resolve_commands(
    plugin: &str,
    manifest: &Path,
    root: &Path,
    raw: &[String],
) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for (index, entry) in raw.iter().enumerate() {
        let path =
            safe_relative_path(plugin, manifest, root, &format!("commands[{index}]"), entry)?;
        if !path.is_dir() && path.extension().and_then(|e| e.to_str()) != Some("md") {
            return Err(PluginError::field(
                plugin,
                manifest,
                format!("commands[{index}]"),
                format!("'{entry}' must be a directory or a .md file"),
            ));
        }
        out.push(path);
    }
    Ok(out)
}

pub(crate) fn resolve_instructions(
    plugin: &str,
    manifest: &Path,
    root: &Path,
    raw: &[String],
) -> Result<(Vec<PathBuf>, Vec<String>)> {
    if raw.len() > MAX_INSTRUCTION_FILES {
        return Err(PluginError::field(
            plugin,
            manifest,
            "instructions",
            format!("at most {MAX_INSTRUCTION_FILES} instruction entries per plugin"),
        ));
    }
    let mut files = Vec::new();
    let mut texts = Vec::new();
    for (index, entry) in raw.iter().enumerate() {
        let field = format!("instructions[{index}]");
        if entry.trim().starts_with("./") {
            let path = safe_relative_path(plugin, manifest, root, &field, entry)?;
            let bytes = std::fs::read(&path).map_err(|e| {
                PluginError::field(plugin, manifest, &field, format!("cannot read: {e}"))
            })?;
            if bytes.len() > MAX_INSTRUCTION_BYTES {
                return Err(PluginError::field(
                    plugin,
                    manifest,
                    &field,
                    format!(
                        "instruction file exceeds {MAX_INSTRUCTION_BYTES} bytes (got {})",
                        bytes.len()
                    ),
                ));
            }
            texts.push(String::from_utf8_lossy(&bytes).trim().to_string());
            files.push(path);
        } else {
            if entry.len() > MAX_INSTRUCTION_BYTES {
                return Err(PluginError::field(
                    plugin,
                    manifest,
                    &field,
                    format!(
                        "inline instruction exceeds {MAX_INSTRUCTION_BYTES} bytes (got {})",
                        entry.len()
                    ),
                ));
            }
            texts.push(entry.trim().to_string());
        }
    }
    Ok((files, texts))
}

pub(crate) fn validate_server_paths(
    plugin: &str,
    manifest: &Path,
    root: &Path,
    server: &str,
    config: &ServerConfig,
) -> Result<()> {
    let ServerConfig::Stdio(stdio) = config else {
        return Ok(());
    };
    if stdio.command.starts_with("./") {
        ensure_inside(
            plugin,
            manifest,
            root,
            &format!("mcpServers.{server}.command"),
            &stdio.command,
        )?;
    }
    if let Some(cwd) = &stdio.cwd
        && cwd.starts_with("./")
    {
        ensure_inside(
            plugin,
            manifest,
            root,
            &format!("mcpServers.{server}.cwd"),
            cwd,
        )?;
    }
    Ok(())
}
