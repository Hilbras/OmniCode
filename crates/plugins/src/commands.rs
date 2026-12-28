//! Plugin slash commands: Markdown files with YAML frontmatter (`description`,
//! optional `name`) and a body prompt. Commands are registered as
//! `<plugin>:<command>` and substitute `$ARGUMENTS` (or append `ARGUMENTS: ...`).

use std::path::{Path, PathBuf};

use crate::error::{PluginError, Result};
use crate::limits::{MAX_COMMAND_BODY_BYTES, MAX_COMMAND_DESCRIPTION_CHARS};
use crate::manifest_paths::safe_relative_path;

/// One parsed plugin command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCommand {
    pub plugin: String,
    pub name: String,
    pub description: String,
    pub body: String,
    pub path: PathBuf,
}

impl PluginCommand {
    /// Full slash name `<plugin>:<command>`.
    pub fn slash_name(&self) -> String {
        format!("{}:{}", self.plugin, self.name)
    }

    /// Render the prompt for the given arguments.
    pub fn render(&self, args: &str) -> String {
        let args = args.trim();
        if self.body.contains("$ARGUMENTS") {
            self.body.replace("$ARGUMENTS", args)
        } else if args.is_empty() {
            self.body.clone()
        } else {
            format!("{}\n\nARGUMENTS: {args}", self.body.trim_end())
        }
    }
}

/// Collect commands from the manifest's `commands` paths (dirs or `.md` files).
pub fn load_commands(
    plugin: &str,
    manifest_path: &Path,
    root: &Path,
    paths: &[PathBuf],
) -> Result<Vec<PluginCommand>> {
    let mut out = Vec::new();
    for path in paths {
        if path.is_dir() {
            let mut files = Vec::new();
            collect_md(path, &mut files);
            files.sort();
            for file in files {
                if let Some(cmd) = parse_command(plugin, manifest_path, root, &file)? {
                    out.push(cmd);
                }
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("md")
            && let Some(cmd) = parse_command(plugin, manifest_path, root, path)?
        {
            out.push(cmd);
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

fn collect_md(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_md(&path, out);
        } else if meta.is_file() && path.extension().and_then(|e| e.to_str()) == Some("md") {
            out.push(path);
        }
    }
}

fn parse_command(
    plugin: &str,
    manifest_path: &Path,
    root: &Path,
    file: &Path,
) -> Result<Option<PluginCommand>> {
    let canonical = std::fs::canonicalize(file)
        .map_err(|e| PluginError::manifest(file, format!("command file cannot be read: {e}")))?;
    if !canonical.starts_with(root) {
        return Err(PluginError::manifest(
            file,
            "command file escapes the plugin root",
        ));
    }
    let text = std::fs::read_to_string(&canonical)
        .map_err(|e| PluginError::manifest(&canonical, format!("cannot read: {e}")))?;
    let (frontmatter, body) = split_frontmatter(&text);
    let meta: CommandFrontmatter = match frontmatter {
        Some(yaml) => serde_yaml_ng::from_str(yaml).unwrap_or_default(),
        None => CommandFrontmatter::default(),
    };
    if body.len() > MAX_COMMAND_BODY_BYTES {
        return Err(PluginError::manifest(
            &canonical,
            format!(
                "command body exceeds {MAX_COMMAND_BODY_BYTES} bytes (got {})",
                body.len()
            ),
        ));
    }
    let name = match meta.name.filter(|n| !n.trim().is_empty()) {
        Some(name) => name.trim().to_string(),
        None => derive_name(root, &canonical),
    };
    if name.is_empty() {
        return Ok(None);
    }
    let description = match meta.description.filter(|d| !d.trim().is_empty()) {
        Some(desc) => truncate_chars(desc.trim(), MAX_COMMAND_DESCRIPTION_CHARS),
        None => {
            let first = body
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or("No description provided.");
            truncate_chars(first, MAX_COMMAND_DESCRIPTION_CHARS)
        }
    };
    let _ = manifest_path;
    Ok(Some(PluginCommand {
        plugin: plugin.to_string(),
        name,
        description,
        body: body.trim().to_string(),
        path: canonical,
    }))
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
struct CommandFrontmatter {
    name: Option<String>,
    description: Option<String>,
}

fn derive_name(root: &Path, file: &Path) -> String {
    let rel = file.strip_prefix(root).unwrap_or(file);
    let mut name = rel.with_extension("").to_string_lossy().to_string();
    name = name.replace('\\', "/");
    for prefix in ["commands/", "./commands/"] {
        if let Some(stripped) = name.strip_prefix(prefix) {
            name = stripped.to_string();
            break;
        }
    }
    name.trim_matches('/').to_string()
}

fn split_frontmatter(text: &str) -> (Option<&str>, &str) {
    let mut pos = 0;
    if text.as_bytes().starts_with(&[0xEF, 0xBB, 0xBF]) {
        pos = 3;
    }
    let Some(line_end) = text[pos..].find('\n').map(|i| pos + i) else {
        return (None, text);
    };
    if text[pos..line_end].trim() != "---" {
        return (None, text);
    }
    let start = line_end + 1;
    let mut cursor = start;
    while cursor <= text.len() {
        let next_end = text[cursor..]
            .find('\n')
            .map(|i| cursor + i)
            .unwrap_or(text.len());
        let line = &text[cursor..next_end];
        if line.trim() == "---" || line.trim() == "..." {
            let body_start = if next_end < text.len() {
                next_end + 1
            } else {
                text.len()
            };
            return (Some(&text[start..cursor]), &text[body_start..]);
        }
        if next_end >= text.len() {
            break;
        }
        cursor = next_end + 1;
    }
    (None, text)
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Resolve and validate a command path (used by tests).
pub fn command_path(plugin: &str, manifest: &Path, root: &Path, raw: &str) -> Result<PathBuf> {
    safe_relative_path(plugin, manifest, root, "commands", raw)
}
