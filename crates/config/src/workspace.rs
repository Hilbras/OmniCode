//! `[workspace]` configuration: additional workspace directories allowed by
//! path policy and shown in prompt context. Project-local additions live in
//! `.omnicode/local.toml` (`[workspace] additional_dirs = [...]`).

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ConfigError;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WorkspaceSection {
    /// Additional directories allowed alongside the workspace root.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_dirs: Vec<String>,
}

impl WorkspaceSection {
    pub fn is_empty(&self) -> bool {
        self.additional_dirs.is_empty()
    }

    /// Incremental layer merge: a non-empty list replaces the layer below.
    pub fn merge_from(&mut self, other: &WorkspaceSection) {
        if !other.additional_dirs.is_empty() {
            self.additional_dirs = other.additional_dirs.clone();
        }
    }
}

/// Project-local config path: `<work_dir>/.omnicode/local.toml`.
pub fn local_config_path(work_dir: &Path) -> PathBuf {
    work_dir.join(".omnicode").join("local.toml")
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LocalWorkspaceDoc {
    workspace: WorkspaceSection,
}

/// Read project-local additional workspace dirs (missing file -> empty).
pub fn read_local_workspace(work_dir: &Path) -> Result<WorkspaceSection, ConfigError> {
    let path = local_config_path(work_dir);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(WorkspaceSection::default());
        }
        Err(error) => return Err(ConfigError::Io(error.to_string())),
    };
    let doc: LocalWorkspaceDoc =
        toml::from_str(&text).map_err(|error| ConfigError::Parse(error.to_string()))?;
    Ok(doc.workspace)
}

/// Persist project-local additional dirs, preserving other keys in
/// `.omnicode/local.toml` and writing atomically.
pub fn write_local_workspace(
    work_dir: &Path,
    section: &WorkspaceSection,
) -> Result<(), ConfigError> {
    let path = local_config_path(work_dir);
    let mut doc: toml::Value = if path.exists() {
        let text = std::fs::read_to_string(&path).map_err(|e| ConfigError::Io(e.to_string()))?;
        toml::from_str(&text).map_err(|e| ConfigError::Parse(e.to_string()))?
    } else {
        toml::Value::Table(toml::map::Map::new())
    };
    let table = doc
        .as_table_mut()
        .ok_or_else(|| ConfigError::Parse("local.toml must be a TOML table".into()))?;
    let mut workspace = match table.remove("workspace") {
        Some(toml::Value::Table(table)) => table,
        Some(_) => {
            return Err(ConfigError::Parse(
                "local.toml [workspace] must be a table".into(),
            ));
        }
        None => toml::map::Map::new(),
    };
    if section.additional_dirs.is_empty() {
        workspace.remove("additional_dirs");
    } else {
        workspace.insert(
            "additional_dirs".into(),
            toml::Value::Array(
                section
                    .additional_dirs
                    .iter()
                    .map(|dir| toml::Value::String(dir.clone()))
                    .collect(),
            ),
        );
    }
    if workspace.is_empty() {
        table.remove("workspace");
    } else {
        table.insert("workspace".into(), toml::Value::Table(workspace));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| ConfigError::Io(e.to_string()))?;
    }
    let text = toml::to_string_pretty(&doc).map_err(|e| ConfigError::Parse(e.to_string()))?;
    let tmp = path.with_extension(format!("toml.tmp-{}", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| ConfigError::Io(e.to_string()))?;
    std::fs::rename(&tmp, &path).map_err(|e| ConfigError::Io(e.to_string()))?;
    Ok(())
}
