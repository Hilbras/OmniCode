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

/// Compact constructor for the command table.
const fn cmd(
    name: &'static str,
    aliases: &'static [&'static str],
    description: &'static str,
    argument_hint: &'static str,
) -> SlashCommand {
    SlashCommand {
        name,
        aliases,
        description,
        argument_hint,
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
        aliases: &["task"],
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
        argument_hint: "[here [N]] [--preview] [--aggressive] [focus]",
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
    SlashCommand {
        name: "plugins",
        aliases: &[],
        description: "Manage installed plugins: list, install, enable, disable, remove",
        argument_hint: "[list] | install <path> | info <id> | enable <id> | disable <id> | remove <id> | reload",
    },
    SlashCommand {
        name: "restore",
        aliases: &[],
        description: "Restore files from a previous turn (requires the file_restore flag)",
        argument_hint: "[turn] [--force]",
    },
    SlashCommand {
        name: "add-dir",
        aliases: &[],
        description: "Add an additional workspace directory allowed by path policy (remembered per project)",
        argument_hint: "[path] | list",
    },
    SlashCommand {
        name: "login",
        aliases: &[],
        description: "Sign in to the managed OmniCode account (device flow)",
        argument_hint: "[mainland-cn|global]",
    },
    SlashCommand {
        name: "logout",
        aliases: &["disconnect"],
        description: "Sign out of the managed OmniCode account",
        argument_hint: "",
    },
    cmd(
        "settings",
        &["config"],
        "Open settings: configuration and terminal UI preferences",
        "",
    ),
    cmd(
        "experiments",
        &["experimental"],
        "Toggle experimental feature flags",
        "[on|off]",
    ),
    cmd(
        "editor",
        &[],
        "Open the external editor for the current input",
        "[command]",
    ),
    cmd(
        "secondary-model",
        &["subagent-model"],
        "Set the default model used for subagents",
        "[list|alias|clear]",
    ),
    cmd(
        "reload",
        &[],
        "Reload configuration, MCP servers, skills and plugins",
        "",
    ),
    cmd(
        "reload-tui",
        &[],
        "Reload terminal UI preferences and theme",
        "",
    ),
    cmd(
        "init",
        &[],
        "Generate an AGENTS.md file for this project",
        "",
    ),
    cmd(
        "export-md",
        &["export"],
        "Export the current session transcript as Markdown",
        "[path]",
    ),
    cmd(
        "export-debug-zip",
        &[],
        "Export a redacted debug ZIP archive",
        "[path]",
    ),
    cmd(
        "copy",
        &[],
        "Copy the last response to the clipboard",
        "[last|all]",
    ),
    cmd(
        "web",
        &[],
        "Open the web interface in your browser",
        "[--no-open]",
    ),
    cmd(
        "remote-control",
        &["rc"],
        "Remote control tunnel (planned for Wave 4)",
        "",
    ),
    cmd(
        "desktop",
        &["install-desktop"],
        "Native desktop app (planned for Wave 4)",
        "",
    ),
    cmd(
        "connectors",
        &[],
        "Show configured connectors and connection status",
        "",
    ),
    cmd(
        "feedback",
        &["bug"],
        "Report a bug or send feedback",
        "[message]",
    ),
    cmd(
        "mcp-config",
        &[],
        "Configure MCP servers for this project",
        "",
    ),
    cmd(
        "custom-theme",
        &[],
        "Create or edit a custom terminal UI theme",
        "[edit|reset]",
    ),
    cmd(
        "update-config",
        &[],
        "Update OmniCode configuration",
        "[request]",
    ),
    cmd(
        "check-omnicode-docs",
        &[],
        "Check the OmniCode documentation for this project",
        "",
    ),
    cmd(
        "import-from-cc-codex",
        &[],
        "Import configuration from Claude Code or Codex",
        "",
    ),
    cmd(
        "sub-skill",
        &[],
        "Run a sub-skill (review or consolidate)",
        "[review|consolidate] [args]",
    ),
];

/// Resolve a command name or alias.
pub fn find(name: &str) -> Option<&'static SlashCommand> {
    COMMANDS
        .iter()
        .find(|c| c.name == name || c.aliases.contains(&name))
}

pub use crate::completion_list::{
    Completion, PluginCompletion, SkillCompletion, complete, complete_input, complete_input_with,
    complete_input_with_skills, complete_with, complete_with_skills, completions,
};
