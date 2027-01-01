//! Slash completion rows: builtin commands + dynamic plugin commands.

use crate::commands::{COMMANDS, SlashCommand, find};

/// Placeholder command used for dynamic plugin command completions.
static PLUGIN_PLACEHOLDER: SlashCommand = SlashCommand {
    name: "plugins",
    aliases: &[],
    description: "Plugin command",
    argument_hint: "",
};

/// One dynamic plugin command row (name `<plugin>:<command>` + description).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCompletion {
    pub name: String,
    pub description: String,
}

/// One dynamic skill completion row (external skill, `/skill:<name>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillCompletion {
    pub name: String,
    pub description: String,
}

/// One popup row: a command completion or a leading argument completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub command: &'static SlashCommand,
    /// True when the typed prefix only matched an alias.
    pub via_alias: bool,
    /// Set when this row completes the command's leading argument token.
    pub arg: Option<crate::arg_completion::ArgCompletion>,
    /// Set for dynamic plugin commands (`<plugin>:<command>`).
    pub plugin: Option<PluginCompletion>,
    /// Set for dynamic skill commands (`skill:<name>`).
    pub skill: Option<SkillCompletion>,
}

impl Completion {
    /// Popup label: canonical command name, plugin command name, skill name or
    /// arg value.
    pub fn label(&self) -> String {
        if let Some(skill) = &self.skill {
            return format!("skill:{}", skill.name);
        }
        if let Some(plugin) = &self.plugin {
            return plugin.name.clone();
        }
        if let Some(arg) = self.arg {
            return arg.value.to_string();
        }
        if self.via_alias {
            format!(
                "{} ({})",
                self.command.name,
                self.command.aliases.join(", ")
            )
        } else {
            self.command.name.to_string()
        }
    }

    /// Popup description: skill/plugin description, argument description or hint.
    pub fn description(&self) -> String {
        if let Some(skill) = &self.skill {
            return skill.description.clone();
        }
        if let Some(plugin) = &self.plugin {
            return plugin.description.clone();
        }
        match self.arg {
            Some(arg) => arg.description.to_string(),
            None => self.command.popup_description(),
        }
    }

    /// The slash name this row would run (builtin name, plugin or skill name).
    pub fn slash_name(&self) -> &str {
        if let Some(skill) = &self.skill {
            return skill.name.as_str();
        }
        match &self.plugin {
            Some(plugin) => plugin.name.as_str(),
            None => self.command.name,
        }
    }
}

/// Complete an editor draft: subcommands after `/name ` or fuzzy command names.
pub fn complete_input(input: &str) -> Vec<Completion> {
    complete_input_with(input, &[])
}

/// Complete an editor draft including dynamic plugin commands.
pub fn complete_input_with(input: &str, plugins: &[PluginCompletion]) -> Vec<Completion> {
    complete_input_with_skills(input, plugins, &[])
}

/// Complete an editor draft including dynamic plugin and skill commands.
pub fn complete_input_with_skills(
    input: &str,
    plugins: &[PluginCompletion],
    skills: &[SkillCompletion],
) -> Vec<Completion> {
    let trimmed = input.trim_start_matches('/');
    if let Some((name, args)) = trimmed.split_once(' ')
        && let Some(cmd) = find(name)
    {
        return crate::arg_completion::complete(cmd.name, args)
            .into_iter()
            .map(|arg| Completion {
                command: cmd,
                via_alias: false,
                arg: Some(arg),
                plugin: None,
                skill: None,
            })
            .collect();
    }
    complete_with_skills(trimmed, plugins, skills)
}

/// Fuzzy slash completion (old TUI semantics): every token must fuzzy-match
/// the command name; aliases only count when the primary name missed; name
/// matches outrank alias matches; exact/prefix matches sort ahead.
pub fn complete(prefix: &str) -> Vec<Completion> {
    complete_with(prefix, &[])
}

/// Fuzzy slash completion including dynamic plugin commands.
pub fn complete_with(prefix: &str, plugins: &[PluginCompletion]) -> Vec<Completion> {
    complete_with_skills(prefix, plugins, &[])
}

/// Fuzzy slash completion including dynamic plugin and skill commands.
pub fn complete_with_skills(
    prefix: &str,
    plugins: &[PluginCompletion],
    skills: &[SkillCompletion],
) -> Vec<Completion> {
    let trimmed = prefix.trim_start_matches('/');
    let lower = trimmed.to_lowercase();
    let tokens: Vec<&str> = lower.split_whitespace().collect();
    if tokens.is_empty() {
        let mut rows: Vec<Completion> = COMMANDS
            .iter()
            .map(|command| Completion {
                command,
                via_alias: false,
                arg: None,
                plugin: None,
                skill: None,
            })
            .collect();
        for plugin in plugins {
            rows.push(Completion {
                command: &PLUGIN_PLACEHOLDER,
                via_alias: false,
                arg: None,
                plugin: Some(plugin.clone()),
                skill: None,
            });
        }
        for skill in skills {
            rows.push(Completion {
                command: &PLUGIN_PLACEHOLDER,
                via_alias: false,
                arg: None,
                plugin: None,
                skill: Some(skill.clone()),
            });
        }
        return rows;
    }
    let mut plugin_matches: Vec<(i64, &PluginCompletion)> = Vec::new();
    for plugin in plugins {
        if let Some(score) = score_tokens(&tokens, &plugin.name) {
            plugin_matches.push((score, plugin));
        }
    }
    let mut skill_matches: Vec<(i64, &SkillCompletion)> = Vec::new();
    for skill in skills {
        let qualified = format!("skill:{}", skill.name);
        if let Some(score) = score_tokens(&tokens, &qualified) {
            skill_matches.push((score, skill));
        }
    }
    let mut matches: Vec<(i64, bool, &'static SlashCommand)> = Vec::new();
    for cmd in COMMANDS {
        if let Some(score) = score_tokens(&tokens, cmd.name) {
            matches.push((score, false, cmd));
            continue;
        }
        let mut best: Option<i64> = None;
        for alias in cmd.aliases {
            if let Some(score) = score_tokens(&tokens, alias) {
                best = Some(match best {
                    Some(prev) => prev.min(score),
                    None => score,
                });
            }
        }
        if let Some(score) = best {
            matches.push((score, true, cmd));
        }
    }
    matches.sort_by_key(|(score, via_alias, _)| (*score, *via_alias));
    let mut out: Vec<Completion> = matches
        .into_iter()
        .map(|(_, via_alias, command)| Completion {
            command,
            via_alias,
            arg: None,
            plugin: None,
            skill: None,
        })
        .collect();
    plugin_matches.sort_by_key(|(score, _)| *score);
    for (_, plugin) in plugin_matches {
        out.push(Completion {
            command: &PLUGIN_PLACEHOLDER,
            via_alias: false,
            arg: None,
            plugin: Some(plugin.clone()),
            skill: None,
        });
    }
    skill_matches.sort_by_key(|(score, _)| *score);
    for (_, skill) in skill_matches {
        out.push(Completion {
            command: &PLUGIN_PLACEHOLDER,
            via_alias: false,
            arg: None,
            plugin: None,
            skill: Some(skill.clone()),
        });
    }
    out
}

fn score_tokens(tokens: &[&str], text: &str) -> Option<i64> {
    let mut score = 0i64;
    for token in tokens {
        let m = crate::pages::widgets::fuzzy_match(token, text)?;
        score += m;
    }
    Some(score)
}

/// Convenience list of matching commands (without match metadata).
pub fn completions(prefix: &str) -> Vec<&'static SlashCommand> {
    complete(prefix).into_iter().map(|c| c.command).collect()
}
