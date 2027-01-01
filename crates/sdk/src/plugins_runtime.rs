//! SDK plugin wiring (spec 0024b): enabled plugin contributions for skills,
//! agents, MCP servers, hooks, slash commands and system-prompt instructions.

use std::path::{Path, PathBuf};

use omnicode_config::Config;
use omnicode_hooks::{HookContext, HookDef, HookRunner, HookSet};
use omnicode_mcp::config::ServerConfig;
use omnicode_plugins::{PluginCommand, PluginContributions, contributions_for, host_version};
use omnicode_skills::{SkillRoot, SkillSource};

/// Load enabled plugin contributions for a home/config, filtering plugins
/// denied by `plugin.use` policy statements.
pub fn contributions(home: &Path, config: &Config) -> PluginContributions {
    let raw = contributions_for(home, config);
    let gate = crate::policy_gate::PolicyGate::from_config(config);
    if raw
        .manifests
        .iter()
        .all(|manifest| gate.plugin_use(&manifest.manifest.name))
    {
        return raw;
    }
    let diagnostics = raw.diagnostics;
    let manifests = raw
        .manifests
        .into_iter()
        .filter(|manifest| gate.plugin_use(&manifest.manifest.name))
        .collect();
    omnicode_plugins::build_contributions(home, manifests, diagnostics)
}

/// Skill roots contributed by enabled plugins (lowest priority).
pub fn plugin_skill_roots(home: &Path, config: &Config) -> Vec<SkillRoot> {
    let contrib = contributions(home, config);
    contrib
        .skill_dirs
        .iter()
        .enumerate()
        .map(|(index, (_id, dir))| {
            SkillRoot::new(
                dir.clone(),
                SkillSource::Plugin,
                50u32.saturating_sub(index as u32),
            )
        })
        .collect()
}

/// Extend standard skill roots with enabled plugin skill roots.
pub fn skill_roots(
    home: &Path,
    cwd: &Path,
    extra: &[(PathBuf, SkillSource)],
    include_project: bool,
    config: &Config,
) -> Vec<SkillRoot> {
    skill_roots_with_dirs(home, cwd, extra, include_project, config, &[])
}

/// Like [`skill_roots`], but when `explicit_dirs` is non-empty those
/// directories replace the user + project roots (still extended with plugin
/// roots). Used by `--skills-dir`.
pub fn skill_roots_with_dirs(
    home: &Path,
    cwd: &Path,
    extra: &[(PathBuf, SkillSource)],
    include_project: bool,
    config: &Config,
    explicit_dirs: &[PathBuf],
) -> Vec<SkillRoot> {
    let mut roots = if explicit_dirs.is_empty() {
        omnicode_skills::roots_for(home, cwd, extra, include_project)
    } else {
        explicit_dirs
            .iter()
            .enumerate()
            .map(|(index, dir)| {
                SkillRoot::new(
                    dir.clone(),
                    SkillSource::User,
                    300u32.saturating_sub(index as u32),
                )
            })
            .collect()
    };
    roots.extend(plugin_skill_roots(home, config));
    roots
}

/// Plugin agent directories `(plugin_id, dir)` for subagent discovery.
pub fn agent_dirs(home: &Path, config: &Config) -> Vec<(String, PathBuf)> {
    contributions(home, config).agent_dirs
}

/// Plugin MCP servers keyed `<plugin>__<server>`.
pub fn mcp_servers(
    home: &Path,
    config: &Config,
) -> std::collections::BTreeMap<String, ServerConfig> {
    contributions(home, config).mcp_servers
}

/// Plugin hook definitions (with plugin root cwd and env).
pub fn hook_defs(home: &Path, config: &Config) -> Vec<HookDef> {
    contributions(home, config).hooks
}

/// Installed plugin records for a home.
pub fn installed(home: &Path) -> Vec<omnicode_plugins::InstalledPlugin> {
    omnicode_plugins::InstalledState::load(home)
        .map(|state| state.plugins.into_values().collect())
        .unwrap_or_default()
}

/// Plugin slash commands (`<plugin>:<command>`).
pub fn commands(home: &Path, config: &Config) -> Vec<PluginCommand> {
    contributions(home, config).commands
}

/// Find a plugin command by `<plugin>:<command>` or unique short name.
pub fn find_command(home: &Path, config: &Config, name: &str) -> Option<PluginCommand> {
    contributions(home, config).find_command(name).cloned()
}

/// System-prompt instruction text contributed by enabled plugins (`None`
/// when no plugin contributes instructions).
pub fn instruction_text(home: &Path, config: &Config) -> Option<String> {
    let text = contributions(home, config).instruction_text;
    (!text.trim().is_empty()).then_some(text)
}

/// Build a hook runner combining config `[[hooks]]` and enabled plugin hooks.
pub fn runner_for(home: &Path, config: &Config, ctx: HookContext) -> Option<HookRunner> {
    let mut defs = contributions(home, config).hooks;
    if let Ok(config_defs) = omnicode_hooks::defs_from_section(&config.hooks) {
        defs.extend(config_defs);
    }
    if defs.is_empty() {
        return None;
    }
    HookSet::new(defs)
        .ok()
        .map(|set| HookRunner::new(std::sync::Arc::new(set), ctx))
}

/// Plugin diagnostics for enabled plugins (broken manifests etc.).
pub fn diagnostics(home: &Path, config: &Config) -> Vec<String> {
    contributions(home, config).diagnostics
}

/// Host version used for `engines.omnicode` checks.
pub fn engine_host_version() -> &'static str {
    host_version()
}
