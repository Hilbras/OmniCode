//! Slash-command argument completions (old `completeLeadingArg`).
//!
//! Only the leading argument token is completed; once the user has typed a
//! space after it free-form text is never clobbered. Completing the sole exact
//! match is suppressed so Enter submits instead of confirming a no-op.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArgCompletion {
    pub value: &'static str,
    pub description: &'static str,
}

const SWARM_ARGS: &[ArgCompletion] = &[
    ArgCompletion {
        value: "on",
        description: "Turn swarm mode on",
    },
    ArgCompletion {
        value: "off",
        description: "Turn swarm mode off",
    },
];

const TOWER_ARGS: &[ArgCompletion] = &[
    ArgCompletion {
        value: "status",
        description: "Report tower status",
    },
    ArgCompletion {
        value: "teardown",
        description: "Tear down the tower",
    },
    ArgCompletion {
        value: "on",
        description: "Turn tower mode on",
    },
    ArgCompletion {
        value: "off",
        description: "Turn tower mode off",
    },
];

const MEMORY_ARGS: &[ArgCompletion] = &[
    ArgCompletion {
        value: "list",
        description: "List the memories visible to this session",
    },
    ArgCompletion {
        value: "show",
        description: "Show one memory by id",
    },
    ArgCompletion {
        value: "confirm",
        description: "Trust a memory the agent saved",
    },
    ArgCompletion {
        value: "forget",
        description: "Invalidate a memory",
    },
    ArgCompletion {
        value: "export",
        description: "Export the visible memories to JSON",
    },
    ArgCompletion {
        value: "pending",
        description: "List memory writes waiting for approval",
    },
    ArgCompletion {
        value: "approve",
        description: "Approve a pending memory write",
    },
];

const PLUGINS_ARGS: &[ArgCompletion] = &[
    ArgCompletion {
        value: "list",
        description: "List installed plugins",
    },
    ArgCompletion {
        value: "install",
        description: "Install a plugin from a local directory",
    },
    ArgCompletion {
        value: "info",
        description: "Show plugin details and diagnostics",
    },
    ArgCompletion {
        value: "enable",
        description: "Enable an installed plugin",
    },
    ArgCompletion {
        value: "disable",
        description: "Disable an installed plugin",
    },
    ArgCompletion {
        value: "remove",
        description: "Remove an installed plugin",
    },
    ArgCompletion {
        value: "reload",
        description: "Reload installed plugins",
    },
];

const GOAL_ARGS: &[ArgCompletion] = &[
    ArgCompletion {
        value: "status",
        description: "Show the current goal",
    },
    ArgCompletion {
        value: "pause",
        description: "Pause the active goal",
    },
    ArgCompletion {
        value: "resume",
        description: "Resume a paused goal",
    },
    ArgCompletion {
        value: "cancel",
        description: "Cancel and remove the current goal",
    },
    ArgCompletion {
        value: "replace",
        description: "Replace the current goal with a new objective",
    },
    ArgCompletion {
        value: "next",
        description: "Queue an upcoming goal",
    },
];

/// Complete the leading argument token for a known command.
pub fn complete(command: &str, prefix: &str) -> Vec<ArgCompletion> {
    if prefix.contains(' ') {
        return Vec::new();
    }
    let specs = match command {
        "swarm" => SWARM_ARGS,
        "tower" => TOWER_ARGS,
        "goal" => GOAL_ARGS,
        "memory" => MEMORY_ARGS,
        "plugins" => PLUGINS_ARGS,
        _ => return Vec::new(),
    };
    let lower = prefix.to_ascii_lowercase();
    let items: Vec<ArgCompletion> = specs
        .iter()
        .copied()
        .filter(|spec| spec.value.starts_with(&lower))
        .collect();
    if items.len() == 1 && items[0].value.eq_ignore_ascii_case(prefix) {
        return Vec::new();
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(command: &str, prefix: &str) -> Vec<&'static str> {
        complete(command, prefix)
            .into_iter()
            .map(|item| item.value)
            .collect()
    }

    #[test]
    fn swarm_prefix_and_exact_rules() {
        assert_eq!(values("swarm", ""), ["on", "off"]);
        assert_eq!(values("swarm", "O"), ["on", "off"]);
        let off = complete("swarm", "of");
        assert_eq!(
            off,
            [ArgCompletion {
                value: "off",
                description: "Turn swarm mode off"
            }]
        );
        assert!(values("swarm", "on").is_empty());
        assert!(values("swarm", "off").is_empty());
        assert!(values("swarm", "Ship feature X").is_empty());
    }

    #[test]
    fn tower_and_goal_prefixes() {
        assert_eq!(values("tower", ""), ["status", "teardown", "on", "off"]);
        assert_eq!(values("tower", "T"), ["teardown"]);
        assert!(values("tower", "on").is_empty());
        assert_eq!(values("goal", "p"), ["pause"]);
        assert!(values("goal", "status").is_empty());
        assert!(complete("unknown", "").is_empty());
    }
}
