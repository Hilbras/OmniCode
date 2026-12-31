//! Plugin manifest parsing and validation (`omnicode.plugin.json` or
//! `.omnicode-plugin/plugin.json`).
//!
//! Declarative contributions only: `skills`, `agents`, `mcpServers`, `hooks`,
//! `commands`, `instructions`. Executable fields (`tools`, `apps`, `inject`,
//! `bootstrap`) are rejected. Permissions are required for each executable
//! surface used (`hooks`, `commands`, `mcpServers`). `engines.omnicode` is a
//! semver range checked against the host version.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use omnicode_config::HookConfig;
use omnicode_mcp::config::ServerConfig;
use serde::Deserialize;
use serde_json::Value;

use crate::error::{PluginError, Result};
use crate::limits::{MAX_COMMANDS_PER_PLUGIN, MAX_HOOKS_PER_PLUGIN, PLUGIN_NAME_MAX};
use crate::manifest_paths::{
    canonical_or_owned, ensure_inside, resolve_commands, resolve_dirs, resolve_instructions,
    validate_server_paths,
};

/// Manifest file locations relative to a plugin root (first wins).
pub const MANIFEST_FILES: [&str; 2] = ["omnicode.plugin.json", ".omnicode-plugin/plugin.json"];

/// Executable fields that the parser refuses.
pub const REJECTED_FIELDS: [&str; 4] = ["tools", "apps", "inject", "bootstrap"];

/// Declarative surfaces allowed in a manifest.
pub const ALLOWED_PERMISSIONS: [&str; 3] = ["hooks", "commands", "mcpServers"];

/// A string or list of strings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StringList(pub Vec<String>);

impl<'de> Deserialize<'de> for StringList {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum OneOrMany {
            One(String),
            Many(Vec<String>),
        }
        match OneOrMany::deserialize(deserializer)? {
            OneOrMany::One(s) => Ok(StringList(vec![s])),
            OneOrMany::Many(v) => Ok(StringList(v)),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Engines {
    pub omnicode: Option<String>,
}

/// Parsed plugin manifest.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub engines: Engines,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub skills: StringList,
    #[serde(default)]
    pub agents: StringList,
    #[serde(default, rename = "mcpServers")]
    pub mcp_servers: BTreeMap<String, Value>,
    #[serde(default)]
    pub hooks: Vec<Value>,
    #[serde(default)]
    pub commands: StringList,
    #[serde(default)]
    pub instructions: StringList,
}

/// Fully validated manifest plus resolved paths.
#[derive(Debug, Clone)]
pub struct ValidatedManifest {
    pub manifest: PluginManifest,
    pub path: PathBuf,
    pub root: PathBuf,
    pub skills: Vec<PathBuf>,
    pub agents: Vec<PathBuf>,
    pub mcp_servers: BTreeMap<String, ServerConfig>,
    pub hooks: Vec<HookConfig>,
    pub commands: Vec<PathBuf>,
    pub instruction_files: Vec<PathBuf>,
    pub instruction_texts: Vec<String>,
}

/// Find the manifest path in a plugin root.
pub fn manifest_path(root: &Path) -> Option<PathBuf> {
    MANIFEST_FILES
        .iter()
        .map(|rel| root.join(rel))
        .find(|path| path.is_file())
}

/// Validate a plugin id: `[a-z0-9][a-z0-9_-]{0,63}`.
pub fn valid_plugin_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit() => {}
        _ => return false,
    }
    name.len() <= PLUGIN_NAME_MAX
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// Parse and validate the manifest in `root`.
pub fn load_manifest(root: &Path, host_version: &str) -> Result<ValidatedManifest> {
    let path = manifest_path(root).ok_or_else(|| {
        PluginError::manifest(
            root,
            format!(
                "missing manifest (expected {})",
                MANIFEST_FILES.join(" or ")
            ),
        )
    })?;
    let text = std::fs::read_to_string(&path)
        .map_err(|e| PluginError::manifest(&path, format!("cannot read: {e}")))?;
    let raw: Value = serde_json::from_str(&text)
        .map_err(|e| PluginError::manifest(&path, format!("invalid JSON: {e}")))?;
    validate_manifest_value(root, &path, &raw, host_version)
}

/// Validate a raw manifest JSON value located at `path` inside `root`.
pub fn validate_manifest_value(
    root: &Path,
    path: &Path,
    raw: &Value,
    host_version: &str,
) -> Result<ValidatedManifest> {
    let object = raw
        .as_object()
        .ok_or_else(|| PluginError::manifest(path, "manifest must be a JSON object"))?;
    let name_hint = object
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    // Executable fields are rejected outright (no plugin code is loaded).
    for field in REJECTED_FIELDS {
        if object.contains_key(field) {
            return Err(PluginError::field(
                &name_hint,
                path,
                field,
                format!(
                    "executable field '{field}' is not supported; plugins are declarative only"
                ),
            ));
        }
    }

    let manifest: PluginManifest = serde_json::from_value(raw.clone()).map_err(|e| {
        let field = e.to_string();
        let field = field
            .split("unknown field")
            .nth(1)
            .and_then(|rest| rest.trim().split('`').nth(1))
            .unwrap_or("manifest")
            .to_string();
        PluginError::field(&name_hint, path, field, format!("invalid manifest: {e}"))
    })?;

    if !valid_plugin_name(&manifest.name) {
        return Err(PluginError::field(
            &manifest.name,
            path,
            "name",
            format!(
                "plugin name must match [a-z0-9][a-z0-9_-]{{0,63}} (got '{}')",
                manifest.name
            ),
        ));
    }
    if let Some(version) = &manifest.version
        && semver::Version::parse(version).is_err()
    {
        return Err(PluginError::field(
            &manifest.name,
            path,
            "version",
            format!("version must be semver (got '{version}')"),
        ));
    }
    check_engines(&manifest, path, host_version)?;
    check_permissions(&manifest, path)?;

    let root = canonical_or_owned(root);
    let skills = resolve_dirs(
        &manifest.name,
        path,
        &root,
        "skills",
        &manifest.skills.0,
        "./skills",
    )?;
    let agents = resolve_dirs(
        &manifest.name,
        path,
        &root,
        "agents",
        &manifest.agents.0,
        "./agents",
    )?;
    let commands = resolve_commands(&manifest.name, path, &root, &manifest.commands.0)?;

    let mut mcp_servers = BTreeMap::new();
    for (server, value) in &manifest.mcp_servers {
        let parsed = ServerConfig::parse(value).map_err(|e| {
            PluginError::field(&manifest.name, path, format!("mcpServers.{server}"), e)
        })?;
        validate_server_paths(&manifest.name, path, &root, server, &parsed)?;
        mcp_servers.insert(server.clone(), parsed);
    }

    if manifest.hooks.len() > MAX_HOOKS_PER_PLUGIN {
        return Err(PluginError::field(
            &manifest.name,
            path,
            "hooks",
            format!("at most {MAX_HOOKS_PER_PLUGIN} hooks per plugin"),
        ));
    }
    let mut hooks = Vec::new();
    for (index, value) in manifest.hooks.iter().enumerate() {
        let hook: HookConfig = serde_json::from_value(value.clone()).map_err(|e| {
            PluginError::field(
                &manifest.name,
                path,
                format!("hooks[{index}]"),
                format!("invalid hook rule: {e}"),
            )
        })?;
        if let Some(cwd) = &hook.cwd {
            if !cwd.starts_with("./") {
                return Err(PluginError::field(
                    &manifest.name,
                    path,
                    format!("hooks[{index}].cwd"),
                    "cwd must be a ./ relative path inside the plugin root",
                ));
            }
            ensure_inside(
                &manifest.name,
                path,
                &root,
                &format!("hooks[{index}].cwd"),
                cwd,
            )?;
        }
        hooks.push(hook);
    }

    if manifest.commands.0.len() > MAX_COMMANDS_PER_PLUGIN {
        return Err(PluginError::field(
            &manifest.name,
            path,
            "commands",
            format!("at most {MAX_COMMANDS_PER_PLUGIN} command paths per plugin"),
        ));
    }

    let (instruction_files, instruction_texts) =
        resolve_instructions(&manifest.name, path, &root, &manifest.instructions.0)?;

    Ok(ValidatedManifest {
        manifest,
        path: path.to_path_buf(),
        root,
        skills,
        agents,
        mcp_servers,
        hooks,
        commands,
        instruction_files,
        instruction_texts,
    })
}

fn check_engines(manifest: &PluginManifest, path: &Path, host_version: &str) -> Result<()> {
    let Some(range) = manifest.engines.omnicode.as_deref() else {
        return Ok(());
    };
    let req = semver::VersionReq::parse(range).map_err(|e| {
        PluginError::field(
            &manifest.name,
            path,
            "engines.omnicode",
            format!("invalid semver range '{range}': {e}"),
        )
    })?;
    let host = semver::Version::parse(host_version).map_err(|e| {
        PluginError::field(
            &manifest.name,
            path,
            "engines.omnicode",
            format!("invalid host version '{host_version}': {e}"),
        )
    })?;
    if !req.matches(&host) {
        return Err(PluginError::field(
            &manifest.name,
            path,
            "engines.omnicode",
            format!("requires omnicode {range} but host is {host_version}"),
        ));
    }
    Ok(())
}

fn check_permissions(manifest: &PluginManifest, path: &Path) -> Result<()> {
    for permission in &manifest.permissions {
        if !ALLOWED_PERMISSIONS.contains(&permission.as_str()) {
            return Err(PluginError::field(
                &manifest.name,
                path,
                "permissions",
                format!(
                    "unknown permission '{permission}' (allowed: {})",
                    ALLOWED_PERMISSIONS.join(", ")
                ),
            ));
        }
    }
    let mut required = Vec::new();
    if !manifest.hooks.is_empty() {
        required.push("hooks");
    }
    if !manifest.commands.0.is_empty() {
        required.push("commands");
    }
    if !manifest.mcp_servers.is_empty() {
        required.push("mcpServers");
    }
    for surface in required {
        if !manifest.permissions.iter().any(|p| p == surface) {
            return Err(PluginError::field(
                &manifest.name,
                path,
                "permissions",
                format!(
                    "manifest uses '{surface}' but does not declare it in permissions (add \"{surface}\")"
                ),
            ));
        }
    }
    Ok(())
}
