//! Slash command registry (data only; dispatch lives in `app.rs`).

/// One slash command entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlashCommand {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub description: &'static str,
    /// Old-style argument hint shown in the popup before the description
    /// (`[on|off] | <task>`), or empty when the command takes no arguments.
    pub argument_hint: &'static str,
}

impl SlashCommand {
    /// Popup description: `argumentHint — description` (old
    /// `formatSlashCommandDescription`).
    pub fn popup_description(&self) -> String {
        if self.argument_hint.is_empty() {
            self.description.to_string()
        } else if self.description.is_empty() {
            self.argument_hint.to_string()
        } else {
            format!("{} — {}", self.argument_hint, self.description)
        }
    }
}

/// Commands the TUI recognises.
pub const COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        name: "help",
        aliases: &["h", "?"],
        description: "Show available commands and shortcuts",
        argument_hint: "",
    },
    SlashCommand {
        name: "yolo",
        aliases: &["yes"],
        description: "Never Ask mode: never interrupts you; everything runs and is decided automatically.",
        argument_hint: "",
    },
    SlashCommand {
        name: "auto",
        aliases: &[],
        description: "Ask When Needed mode: routine edits and commands run automatically; risky actions, questions, and plans still ask.",
        argument_hint: "",
    },
    SlashCommand {
        name: "permission",
        aliases: &[],
        description: "Select permission mode",
        argument_hint: "",
    },
    SlashCommand {
        name: "model",
        aliases: &[],
        description: "Switch LLM model",
        argument_hint: "",
    },
    SlashCommand {
        name: "effort",
        aliases: &["thinking"],
        description: "Switch thinking effort",
        argument_hint: "[low|medium|high]",
    },
    SlashCommand {
        name: "provider",
        aliases: &["providers"],
        description: "Manage AI providers (add / delete / refresh)",
        argument_hint: "",
    },
    SlashCommand {
        name: "skills",
        aliases: &[],
        description: "Browse available skills",
        argument_hint: "",
    },
    SlashCommand {
        name: "tasks",
        aliases: &[],
        description: "Browse background tasks, inspect output and stop them",
        argument_hint: "",
    },
    SlashCommand {
        name: "subagents",
        aliases: &[],
        description: "Browse available subagent profiles",
        argument_hint: "",
    },
    SlashCommand {
        name: "mcp",
        aliases: &[],
        description: "Manage MCP servers: add, edit, test and remove them",
        argument_hint: "",
    },
    SlashCommand {
        name: "tools",
        aliases: &["tool"],
        description: "List builtin tools",
        argument_hint: "",
    },
    SlashCommand {
        name: "sessions",
        aliases: &["resume"],
        description: "Browse and resume sessions",
        argument_hint: "",
    },
    SlashCommand {
        name: "title",
        aliases: &["rename"],
        description: "Set or show session title",
        argument_hint: "<title>",
    },
    SlashCommand {
        name: "fork",
        aliases: &[],
        description: "Fork the current session into a copy without switching to it",
        argument_hint: "",
    },
    SlashCommand {
        name: "plan",
        aliases: &[],
        description: "Toggle plan mode",
        argument_hint: "[on|off|clear]",
    },
    SlashCommand {
        name: "swarm",
        aliases: &[],
        description: "Toggle swarm mode or run one task in swarm mode",
        argument_hint: "[on|off] | <task>",
    },
    SlashCommand {
        name: "tower",
        aliases: &[],
        description: "Report tower status, toggle tower mode, or turn it on with a base branch",
        argument_hint: "[status|teardown|on|off] | <base-branch>",
    },
    SlashCommand {
        name: "context",
        aliases: &[],
        description: "Set how much context a model may fill",
        argument_hint: "[200k|1M|reset]",
    },
    SlashCommand {
        name: "status",
        aliases: &[],
        description: "Show current session and runtime status",
        argument_hint: "",
    },
    SlashCommand {
        name: "new",
        aliases: &["clear"],
        description: "Start a fresh session",
        argument_hint: "",
    },
    SlashCommand {
        name: "theme",
        aliases: &[],
        description: "Set the terminal UI theme",
        argument_hint: "[dark|light]",
    },
    SlashCommand {
        name: "exit",
        aliases: &["quit"],
        description: "Exit the application",
        argument_hint: "",
    },
    SlashCommand {
        name: "version",
        aliases: &[],
        description: "Show version information",
        argument_hint: "",
    },
    SlashCommand {
        name: "goal",
        aliases: &[],
        description: "Start or manage an autonomous goal",
        argument_hint: "[status|pause|resume|cancel|replace|next] | <objective>",
    },
    SlashCommand {
        name: "usage",
        aliases: &[],
        description: "Show session tokens + context window + plan quotas",
        argument_hint: "",
    },
    SlashCommand {
        name: "compact",
        aliases: &[],
        description: "Compact the conversation context",
        argument_hint: "<instruction>",
    },
    SlashCommand {
        name: "undo",
        aliases: &[],
        description: "Withdraw the last prompt from the transcript",
        argument_hint: "",
    },
    SlashCommand {
        name: "btw",
        aliases: &[],
        description: "Ask a forked side agent a question",
        argument_hint: "",
    },
    SlashCommand {
        name: "memory",
        aliases: &[],
        description: "Review, confirm and forget the memories saved for this project",
        argument_hint: "[list [scope] [status]] | show <id> | confirm <id> | forget <id> [reason] | export [path] | pending | approve [id]",
    },
];

/// Resolve a command name or alias.
pub fn find(name: &str) -> Option<&'static SlashCommand> {
    COMMANDS
        .iter()
        .find(|c| c.name == name || c.aliases.contains(&name))
}

/// One popup row: a command completion or a leading argument completion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Completion {
    pub command: &'static SlashCommand,
    /// True when the typed prefix only matched an alias.
    pub via_alias: bool,
    /// Set when this row completes the command's leading argument token.
    pub arg: Option<crate::arg_completion::ArgCompletion>,
}

impl Completion {
    /// Popup label: canonical command name, or the argument value.
    pub fn label(&self) -> String {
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

    /// Popup description: argument description or command hint + description.
    pub fn description(&self) -> String {
        match self.arg {
            Some(arg) => arg.description.to_string(),
            None => self.command.popup_description(),
        }
    }
}

/// Complete an editor draft: subcommands after `/name ` or fuzzy command names.
pub fn complete_input(input: &str) -> Vec<Completion> {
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
            })
            .collect();
    }
    complete(trimmed)
}

/// Fuzzy slash completion (old TUI semantics): every token must fuzzy-match
/// the command name; aliases only count when the primary name missed; name
/// matches outrank alias matches; exact/prefix matches sort ahead.
pub fn complete(prefix: &str) -> Vec<Completion> {
    let trimmed = prefix.trim_start_matches('/');
    let lower = trimmed.to_lowercase();
    let tokens: Vec<&str> = lower.split_whitespace().collect();
    if tokens.is_empty() {
        return COMMANDS
            .iter()
            .map(|command| Completion {
                command,
                via_alias: false,
                arg: None,
            })
            .collect();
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
    matches
        .into_iter()
        .map(|(_, via_alias, command)| Completion {
            command,
            via_alias,
            arg: None,
        })
        .collect()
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
