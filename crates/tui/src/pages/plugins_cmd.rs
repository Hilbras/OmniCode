//! `/plugins` slash command handling (spec 0024c): list, install, info,
//! enable, disable, remove, reload, plus plugin command dispatch.

use omnicode_sdk::plugins_runtime;

use crate::app::{App, TranscriptKind};
use crate::pages::Page;
use crate::pages::plugins::{PluginRow, PluginsPage};

/// Parsed `/plugins` subcommand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedPluginsCommand {
    Open,
    List,
    Install(String),
    Info(String),
    Enable(String),
    Disable(String),
    Remove(String),
    Reload,
    Error(String),
}

pub fn parse_plugins_command(args: &str) -> ParsedPluginsCommand {
    let trimmed = args.trim();
    if trimmed.is_empty() || trimmed == "list" {
        return if trimmed.is_empty() {
            ParsedPluginsCommand::Open
        } else {
            ParsedPluginsCommand::List
        };
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let sub = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("").trim();
    match sub {
        "install" if !rest.is_empty() => ParsedPluginsCommand::Install(rest.to_string()),
        "install" => ParsedPluginsCommand::Error("Usage: /plugins install <path>".into()),
        "info" if !rest.is_empty() => ParsedPluginsCommand::Info(rest.to_string()),
        "info" => ParsedPluginsCommand::Error("Usage: /plugins info <id>".into()),
        "enable" if !rest.is_empty() => ParsedPluginsCommand::Enable(rest.to_string()),
        "enable" => ParsedPluginsCommand::Error("Usage: /plugins enable <id>".into()),
        "disable" if !rest.is_empty() => ParsedPluginsCommand::Disable(rest.to_string()),
        "disable" => ParsedPluginsCommand::Error("Usage: /plugins disable <id>".into()),
        "remove" if !rest.is_empty() => ParsedPluginsCommand::Remove(rest.to_string()),
        "remove" => ParsedPluginsCommand::Error("Usage: /plugins remove <id>".into()),
        "reload" => ParsedPluginsCommand::Reload,
        other => ParsedPluginsCommand::Error(format!(
            "Unknown subcommand \"{other}\". Use: list, install <path>, info <id>, enable <id>, disable <id>, remove <id>, reload."
        )),
    }
}

impl App {
    pub(crate) fn handle_plugins_command(&mut self, args: &str) {
        match parse_plugins_command(args) {
            ParsedPluginsCommand::Open => {
                self.page = Some(Page::Plugins(Box::new(PluginsPage::new(&self.state))));
            }
            ParsedPluginsCommand::List => {
                let rows = PluginRow::load(&self.state);
                if rows.is_empty() {
                    self.add_transcript(TranscriptKind::Info, "No plugins installed.");
                    return;
                }
                let lines: Vec<String> = rows
                    .iter()
                    .map(|row| {
                        format!(
                            "{}  v{}  [{}]  {}",
                            row.id,
                            row.version,
                            if row.enabled { "enabled" } else { "disabled" },
                            row.source
                        )
                    })
                    .collect();
                self.add_transcript(TranscriptKind::Info, lines.join("\n"));
            }
            ParsedPluginsCommand::Install(path) => {
                match omnicode_sdk::plugins::install_local(
                    &self.state.home,
                    std::path::Path::new(&path),
                    plugins_runtime::engine_host_version(),
                ) {
                    Ok(validated) => {
                        self.add_transcript(
                            TranscriptKind::Notice,
                            format!(
                                "Installed plugin {} {}",
                                validated.manifest.name,
                                validated.manifest.version.as_deref().unwrap_or("?")
                            ),
                        );
                    }
                    Err(err) => self.add_transcript(TranscriptKind::Error, err.to_string()),
                }
            }
            ParsedPluginsCommand::Info(id) => {
                let contrib = plugins_runtime::contributions(&self.state.home, &self.state.config);
                let Some(manifest) = contrib.manifests.iter().find(|m| m.manifest.name == id)
                else {
                    let installed = plugins_runtime::installed(&self.state.home)
                        .into_iter()
                        .any(|p| p.id == id);
                    let message = if installed {
                        format!("Plugin {id} is installed but disabled or has errors.")
                    } else {
                        format!("Plugin {id} is not installed.")
                    };
                    self.add_transcript(TranscriptKind::Error, message);
                    return;
                };
                let commands: Vec<String> = contrib
                    .commands
                    .iter()
                    .filter(|c| c.plugin == id)
                    .map(|c| c.slash_name())
                    .collect();
                let mut lines = vec![
                    format!("Plugin {}", manifest.manifest.name),
                    format!(
                        "version: {}",
                        manifest.manifest.version.as_deref().unwrap_or("?")
                    ),
                    format!("path: {}", manifest.path.display()),
                    format!("skills: {}", manifest.skills.len()),
                    format!("agents: {}", manifest.agents.len()),
                    format!("mcp servers: {}", manifest.mcp_servers.len()),
                    format!("hooks: {}", manifest.hooks.len()),
                ];
                if !commands.is_empty() {
                    lines.push(format!("commands: {}", commands.join(", ")));
                }
                if !manifest.instruction_texts.is_empty() {
                    lines.push(format!(
                        "instructions: {} block(s)",
                        manifest.instruction_texts.len()
                    ));
                }
                self.add_transcript(TranscriptKind::Notice, lines.join("\n"));
            }
            ParsedPluginsCommand::Enable(id) => {
                match omnicode_sdk::plugins::set_enabled(&self.state.home, &id, true) {
                    Ok(()) => {
                        self.add_transcript(TranscriptKind::Notice, format!("Plugin {id} enabled."))
                    }
                    Err(err) => self.add_transcript(TranscriptKind::Error, err.to_string()),
                }
            }
            ParsedPluginsCommand::Disable(id) => {
                match omnicode_sdk::plugins::set_enabled(&self.state.home, &id, false) {
                    Ok(()) => self
                        .add_transcript(TranscriptKind::Notice, format!("Plugin {id} disabled.")),
                    Err(err) => self.add_transcript(TranscriptKind::Error, err.to_string()),
                }
            }
            ParsedPluginsCommand::Remove(id) => {
                match omnicode_sdk::plugins::uninstall(&self.state.home, &id) {
                    Ok(()) => {
                        self.add_transcript(TranscriptKind::Notice, format!("Removed plugin {id}."))
                    }
                    Err(err) => self.add_transcript(TranscriptKind::Error, err.to_string()),
                }
            }
            ParsedPluginsCommand::Reload => {
                let diagnostics =
                    plugins_runtime::diagnostics(&self.state.home, &self.state.config);
                if diagnostics.is_empty() {
                    self.add_transcript(TranscriptKind::Notice, "Plugins reloaded.");
                } else {
                    self.add_transcript(
                        TranscriptKind::Error,
                        format!(
                            "Plugins reloaded with diagnostics:\n{}",
                            diagnostics.join("\n")
                        ),
                    );
                }
            }
            ParsedPluginsCommand::Error(message) => {
                self.add_transcript(TranscriptKind::Error, message);
            }
        }
    }

    /// Dispatch a plugin command `<plugin>:<command>` with args; returns true
    /// when the command existed and was submitted.
    pub(crate) fn dispatch_plugin_command(&mut self, name: &str, args: &str) -> bool {
        let Some(command) =
            plugins_runtime::find_command(&self.state.home, &self.state.config, name)
        else {
            return false;
        };
        let rendered = command.render(args);
        self.add_transcript(TranscriptKind::Notice, format!("/{name}"));
        self.submit_user_prompt(&rendered);
        true
    }
}
