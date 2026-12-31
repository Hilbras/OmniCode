//! Declarative plugin contributions: skills roots, agent dirs, MCP servers,
//! hook rules, commands and system-prompt instructions.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use omnicode_config::{Config, HookConfig, HookEventName, PluginsSection};
use omnicode_hooks::{HookDef, HookEvent};
use omnicode_mcp::config::ServerConfig;

use crate::commands::{PluginCommand, load_commands};
use crate::error::Result;
use crate::limits::{HOST_VERSION, MAX_TOTAL_INSTRUCTION_BYTES};
use crate::manifest::ValidatedManifest;
use crate::sources::load_enabled;

/// Aggregated contributions from all enabled plugins.
#[derive(Debug, Clone, Default)]
pub struct PluginContributions {
    pub manifests: Vec<ValidatedManifest>,
    pub diagnostics: Vec<String>,
    /// Skill directories with plugin ids (`SkillSource::Plugin`).
    pub skill_dirs: Vec<(String, PathBuf)>,
    /// Agent directories with plugin ids.
    pub agent_dirs: Vec<(String, PathBuf)>,
    /// MCP servers, keyed `<plugin>__<server>` to avoid collisions.
    pub mcp_servers: BTreeMap<String, ServerConfig>,
    /// Hook rules with plugin cwd/env applied.
    pub hooks: Vec<HookDef>,
    /// Plugin slash commands `<plugin>:<command>`.
    pub commands: Vec<PluginCommand>,
    /// System-prompt instruction blocks (bounded total).
    pub instruction_blocks: Vec<String>,
    /// Joined instruction text for `${plugin_sections}`.
    pub instruction_text: String,
}

impl PluginContributions {
    pub fn is_empty(&self) -> bool {
        self.manifests.is_empty()
    }

    /// Look up a command by `<plugin>:<command>` or `<command>` (unique match).
    pub fn find_command(&self, name: &str) -> Option<&PluginCommand> {
        if let Some(cmd) = self.commands.iter().find(|c| c.slash_name() == name) {
            return Some(cmd);
        }
        let mut matches = self.commands.iter().filter(|c| c.name == name);
        let first = matches.next()?;
        if matches.next().is_none() {
            Some(first)
        } else {
            None
        }
    }
}

/// Load enabled plugins and build their aggregated contributions.
pub fn load_contributions(home: &Path, config: &Config, host_version: &str) -> PluginContributions {
    let (manifests, diagnostics) = load_enabled(home, &config.plugins, host_version);
    build_contributions(home, manifests, diagnostics)
}

/// Build contributions from already-validated manifests.
pub fn build_contributions(
    home: &Path,
    manifests: Vec<ValidatedManifest>,
    mut diagnostics: Vec<String>,
) -> PluginContributions {
    let mut out = PluginContributions {
        manifests,
        diagnostics: Vec::new(),
        ..Default::default()
    };
    let mut total_instructions = 0usize;
    let mut blocks = Vec::new();
    for manifest in &out.manifests {
        let id = manifest.manifest.name.clone();
        for dir in &manifest.skills {
            out.skill_dirs.push((id.clone(), dir.clone()));
        }
        for dir in &manifest.agents {
            out.agent_dirs.push((id.clone(), dir.clone()));
        }
        for (server, cfg) in &manifest.mcp_servers {
            let mut cfg = cfg.clone();
            normalize_server_paths(&manifest.root, &mut cfg);
            out.mcp_servers.insert(format!("{id}__{server}"), cfg);
        }
        for hook in &manifest.hooks {
            match plugin_hook_def(home, &manifest.root, hook) {
                Ok(def) => out.hooks.push(def),
                Err(err) => diagnostics.push(format!("plugin '{id}': {err}")),
            }
        }
        match load_commands(&id, &manifest.path, &manifest.root, &manifest.commands) {
            Ok(commands) => out.commands.extend(commands),
            Err(err) => diagnostics.push(format!("plugin '{id}': {err}")),
        }
        if !manifest.instruction_texts.is_empty() {
            let joined = manifest
                .instruction_texts
                .iter()
                .map(|text| text.trim())
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            if !joined.is_empty() {
                if total_instructions + joined.len() > MAX_TOTAL_INSTRUCTION_BYTES {
                    diagnostics.push(format!(
                        "plugin '{id}': instructions skipped (total plugin instructions exceed {MAX_TOTAL_INSTRUCTION_BYTES} bytes)"
                    ));
                } else {
                    total_instructions += joined.len();
                    blocks.push(format!("## Plugin: {id}\n\n{joined}"));
                }
            }
        }
    }
    out.diagnostics.extend(diagnostics);
    out.instruction_text = blocks.join("\n\n");
    out.instruction_blocks = blocks;
    out
}

fn normalize_server_paths(root: &Path, cfg: &mut ServerConfig) {
    if let ServerConfig::Stdio(stdio) = cfg {
        if stdio.command.starts_with("./") {
            stdio.command = root
                .join(stdio.command.trim_start_matches("./"))
                .display()
                .to_string();
        }
        if let Some(cwd) = &stdio.cwd
            && cwd.starts_with("./")
        {
            stdio.cwd = Some(
                root.join(cwd.trim_start_matches("./"))
                    .display()
                    .to_string(),
            );
        }
    }
}

/// Convert a manifest hook rule into a runtime hook definition with the
/// plugin root as default cwd and plugin environment variables.
pub fn plugin_hook_def(
    home: &Path,
    root: &Path,
    hook: &HookConfig,
) -> std::result::Result<HookDef, String> {
    let event = HookEvent::parse(hook.event.as_str())
        .ok_or_else(|| format!("unknown hook event '{}'", hook.event.as_str()))?;
    let cwd = match hook.cwd.as_deref().filter(|c| !c.trim().is_empty()) {
        Some(raw) if raw.starts_with("./") => {
            let joined = root.join(raw.trim_start_matches("./"));
            std::fs::canonicalize(&joined).unwrap_or(joined)
        }
        Some(raw) => PathBuf::from(raw),
        None => root.to_path_buf(),
    };
    let mut def = HookDef::new(event, hook.command.clone());
    def.matcher = hook.matcher.clone().filter(|m| !m.is_empty());
    def.timeout_secs = hook
        .timeout
        .unwrap_or(crate::limits::default_timeout_secs());
    def.cwd = Some(cwd);
    // Plugin hooks may block or allow, but cannot auto-approve Ask-level tools.
    def.allow_approve = false;
    for (key, value) in &hook.env {
        def.env.insert(key.clone(), value.clone());
    }
    def.env
        .insert("OMNICODE_PLUGIN_ROOT".into(), root.display().to_string());
    def.env
        .insert("OMNICODE_HOME".into(), home.display().to_string());
    def.validate()?;
    Ok(def)
}

/// Convert a `HookEventName` into a runtime `HookEvent` (helper for hosts).
pub fn hook_event_from_config(name: HookEventName) -> Option<HookEvent> {
    HookEvent::parse(name.as_str())
}

/// Enabled plugin ids (sorted) for a home/config.
pub fn enabled_ids(home: &Path, plugins: &PluginsSection) -> Vec<String> {
    crate::sources::enabled_plugins(home, plugins)
        .map(|list| list.into_iter().map(|p| p.id).collect())
        .unwrap_or_default()
}

/// Host version used by manifest engine checks.
pub fn host_version() -> &'static str {
    HOST_VERSION
}

/// Load contributions for a config (convenience with the host version).
pub fn contributions_for(home: &Path, config: &Config) -> PluginContributions {
    load_contributions(home, config, host_version())
}

/// Load contributions ignoring the host version check failures gracefully
/// (used by hosts that want diagnostics instead of errors).
pub fn try_contributions(home: &Path, config: &Config) -> Result<PluginContributions> {
    Ok(load_contributions(home, config, host_version()))
}
