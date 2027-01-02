//! Installed plugin records and local install/upgrade/uninstall.
//!
//! Installed plugins are copied into `<home>/plugins/managed/<id>/` and tracked
//! in `<home>/plugins/installed.json`. Installs are atomic (copy to a temp
//! directory then rename); uninstall removes the managed copy and record.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{PluginError, Result};
use crate::manifest::{ValidatedManifest, load_manifest};

pub const INSTALLED_FILE: &str = "installed.json";
pub const MANAGED_DIR: &str = "managed";

/// One installed plugin record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InstalledPlugin {
    pub id: String,
    pub version: Option<String>,
    pub source: String,
    pub enabled: bool,
}

/// Versioned `installed.json` document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InstalledState {
    pub version: u32,
    pub plugins: BTreeMap<String, InstalledPlugin>,
}

impl InstalledState {
    pub fn load(home: &Path) -> Result<Self> {
        let path = home.join("plugins").join(INSTALLED_FILE);
        if !path.is_file() {
            return Ok(Self {
                version: 1,
                ..Default::default()
            });
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|e| PluginError::Io(format!("{}: {e}", path.display())))?;
        let mut state: Self = serde_json::from_str(&text)
            .map_err(|e| PluginError::Io(format!("{}: {e}", path.display())))?;
        if state.version == 0 {
            state.version = 1;
        }
        Ok(state)
    }

    pub fn save(&self, home: &Path) -> Result<()> {
        let dir = home.join("plugins");
        std::fs::create_dir_all(&dir)
            .map_err(|e| PluginError::Io(format!("{}: {e}", dir.display())))?;
        let path = dir.join(INSTALLED_FILE);
        let tmp = dir.join(format!("{INSTALLED_FILE}.tmp"));
        let text =
            serde_json::to_string_pretty(self).map_err(|e| PluginError::Io(e.to_string()))?;
        std::fs::write(&tmp, text)
            .map_err(|e| PluginError::Io(format!("{}: {e}", tmp.display())))?;
        std::fs::rename(&tmp, &path)
            .map_err(|e| PluginError::Io(format!("{}: {e}", path.display())))
    }
}

/// Managed directory for an installed plugin.
pub fn managed_dir(home: &Path, id: &str) -> PathBuf {
    home.join("plugins").join(MANAGED_DIR).join(id)
}

/// Read the installed state and filter by config enable/disable.
pub fn enabled_plugins(
    home: &Path,
    config: &omnicode_config::PluginsSection,
) -> Result<Vec<InstalledPlugin>> {
    let state = InstalledState::load(home)?;
    Ok(state
        .plugins
        .into_values()
        .filter(|plugin| config.allows(&plugin.id, plugin.enabled))
        .collect())
}

/// Install (or upgrade) a plugin from a local directory.
pub fn install_local(
    home: &Path,
    source_dir: &Path,
    host_version: &str,
) -> Result<ValidatedManifest> {
    let source = std::fs::canonicalize(source_dir).map_err(|e| {
        PluginError::Source(source_dir.display().to_string(), format!("not found: {e}"))
    })?;
    let validated = load_manifest(&source, host_version)?;
    let id = validated.manifest.name.clone();
    let target = managed_dir(home, &id);
    let parent = target
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home.join("plugins").join(MANAGED_DIR));
    std::fs::create_dir_all(&parent)
        .map_err(|e| PluginError::Io(format!("{}: {e}", parent.display())))?;
    let staging = parent.join(format!(".{id}.tmp-{}", std::process::id()));
    if staging.exists() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    copy_tree(&source, &staging)?;
    let backup = parent.join(format!(".{id}.old-{}", std::process::id()));
    if backup.exists() {
        let _ = std::fs::remove_dir_all(&backup);
    }
    if target.exists() {
        std::fs::rename(&target, &backup)
            .map_err(|e| PluginError::Io(format!("{}: {e}", target.display())))?;
    }
    if let Err(err) = std::fs::rename(&staging, &target) {
        let _ = std::fs::rename(&backup, &target);
        let _ = std::fs::remove_dir_all(&staging);
        return Err(PluginError::Io(format!("{}: {err}", target.display())));
    }
    let _ = std::fs::remove_dir_all(&backup);
    let managed = load_manifest(&target, host_version)?;
    let mut state = InstalledState::load(home)?;
    state.plugins.insert(
        id.clone(),
        InstalledPlugin {
            id,
            version: managed.manifest.version.clone(),
            source: source.display().to_string(),
            enabled: true,
        },
    );
    state.save(home)?;
    Ok(managed)
}

/// Remove an installed plugin (record + managed copy).
pub fn uninstall(home: &Path, id: &str) -> Result<()> {
    let mut state = InstalledState::load(home)?;
    if state.plugins.remove(id).is_none() {
        return Err(PluginError::NotFound(id.to_string()));
    }
    let dir = managed_dir(home, id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)
            .map_err(|e| PluginError::Io(format!("{}: {e}", dir.display())))?;
    }
    state.save(home)
}

/// Enable or disable an installed plugin.
pub fn set_enabled(home: &Path, id: &str, enabled: bool) -> Result<()> {
    let mut state = InstalledState::load(home)?;
    let Some(plugin) = state.plugins.get_mut(id) else {
        return Err(PluginError::NotFound(id.to_string()));
    };
    plugin.enabled = enabled;
    state.save(home)
}

/// Load validated manifests for every enabled installed plugin.
/// Broken plugins are skipped with a diagnostic (never fatal).
pub fn load_enabled(
    home: &Path,
    config: &omnicode_config::PluginsSection,
    host_version: &str,
) -> (Vec<ValidatedManifest>, Vec<String>) {
    let mut manifests = Vec::new();
    let mut diagnostics = Vec::new();
    let plugins = match enabled_plugins(home, config) {
        Ok(plugins) => plugins,
        Err(err) => {
            diagnostics.push(err.to_string());
            return (manifests, diagnostics);
        }
    };
    for plugin in plugins {
        let dir = managed_dir(home, &plugin.id);
        match load_manifest(&dir, host_version) {
            Ok(manifest) => manifests.push(manifest),
            Err(err) => diagnostics.push(format!("plugin '{}': {err}", plugin.id)),
        }
    }
    (manifests, diagnostics)
}

fn copy_tree(source: &Path, target: &Path) -> Result<()> {
    std::fs::create_dir_all(target)
        .map_err(|e| PluginError::Io(format!("{}: {e}", target.display())))?;
    let entries = std::fs::read_dir(source)
        .map_err(|e| PluginError::Io(format!("{}: {e}", source.display())))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let dest = target.join(&name);
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|e| PluginError::Io(format!("{}: {e}", path.display())))?;
        if meta.file_type().is_symlink() {
            // Symlinks are not copied (paths must stay inside the plugin root).
            continue;
        }
        if meta.is_dir() {
            copy_tree(&path, &dest)?;
        } else if meta.is_file() {
            std::fs::copy(&path, &dest)
                .map_err(|e| PluginError::Io(format!("{}: {e}", dest.display())))?;
        }
    }
    Ok(())
}
