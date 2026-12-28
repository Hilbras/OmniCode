//! Dangerous-command guard (old `dangerous-command-ask.ts`).
//!
//! Analyzes a bash command through the AST and flags system-destructive
//! commands (`shutdown`, `reboot`, `mkfs*`, `dd of=/dev/...`, `rm -rf` outside
//! `/tmp`, `systemctl poweroff`, …), unwrapping `sudo`/`doas`, `env`/`command`/
//! `exec`/`nohup`/`builtin`/`nice`, nested shells (`bash -c`), `eval` and
//! `busybox`. Commands that cannot be analyzed (parse error, variable operand)
//! yield `Unanalyzable` and ask in non-yolo modes.

use crate::dangerous_support::{
    drop_launch_wrapper_operands, drop_leading_options, is_safe_temp_rm_operand, literal_text,
    normalize_command_name,
};
use crate::parse::{ParseOptions, ParseResult, ParsedCommand, parse_bash};

/// Verdict of the dangerous-command analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DangerousVerdict {
    /// The named command is dangerous (value is the matched name, e.g. `rm -rf`).
    Dangerous(String),
    /// The command could not be analyzed; ask in non-yolo modes.
    Unanalyzable,
}

const MAX_NESTED_SHELL_DEPTH: usize = 4;

const SIMPLE_DANGEROUS_COMMANDS: &[&str] = &[
    "shutdown",
    "halt",
    "poweroff",
    "reboot",
    "bcdedit",
    "diskpart",
    "format",
    "restart-computer",
    "stop-computer",
    "mkfs",
    "wipefs",
];

const PRIVILEGE_WRAPPERS: &[&str] = &["sudo", "doas"];
const PRIVILEGE_VALUE_OPTIONS: &[&str] = &[
    "-u",
    "--user",
    "-g",
    "--group",
    "-h",
    "--host",
    "-p",
    "--prompt",
    "-C",
    "--close-from",
    "-T",
    "--command-timeout",
    "-U",
    "--other-user",
    "-r",
    "--role",
    "-t",
    "--type",
];
const NESTED_SHELLS: &[&str] = &["sh", "bash", "dash", "zsh", "ksh", "ash"];
const LAUNCH_WRAPPERS: &[&str] = &["env", "command", "exec", "nohup", "builtin", "nice"];
const SYSTEMCTL_DANGEROUS_SUBCOMMANDS: &[&str] = &["poweroff", "reboot", "halt", "kexec"];
const SYSTEMCTL_VALUE_OPTIONS: &[&str] = &["-H", "--host", "-M", "--machine"];
const DD_SAFE_DEVICE_TARGETS: &[&str] = &[
    "/dev/null",
    "/dev/zero",
    "/dev/full",
    "/dev/random",
    "/dev/urandom",
    "/dev/stdin",
    "/dev/stdout",
    "/dev/stderr",
];
const SKIPPED_COMMAND_CHILDREN: &[&str] =
    &["variable_assignment", "file_redirect", "heredoc_redirect"];

/// Analyze a command line; `None` means the command is not flagged.
pub fn analyze_command_line(source: &str) -> Option<DangerousVerdict> {
    analyze_source(source, 0, ParseOptions::default())
}

fn analyze_source(source: &str, depth: usize, options: ParseOptions) -> Option<DangerousVerdict> {
    let parsed = parse_bash(source, options);
    let commands = match parsed {
        ParseResult::Ok {
            has_error: true, ..
        } => return Some(DangerousVerdict::Unanalyzable),
        ParseResult::Ok { commands, .. } => commands,
        ParseResult::Aborted => return Some(DangerousVerdict::Unanalyzable),
    };
    for command in &commands {
        if let Some(verdict) = analyze_command(command, depth, options) {
            return Some(verdict);
        }
    }
    None
}

fn analyze_command(
    command: &ParsedCommand,
    depth: usize,
    options: ParseOptions,
) -> Option<DangerousVerdict> {
    let name_node = command.name.as_ref()?;
    let Some(word) = name_node.children.iter().find(|c| c.named) else {
        return Some(DangerousVerdict::Unanalyzable);
    };
    let Some(raw_name) = literal_text(word) else {
        return Some(DangerousVerdict::Unanalyzable);
    };
    if raw_name.is_empty() {
        return Some(DangerousVerdict::Unanalyzable);
    }
    let mut args: Vec<String> = Vec::new();
    let mut dropped = false;
    for child in &command.children {
        if SKIPPED_COMMAND_CHILDREN.contains(&child.kind.as_str()) {
            continue;
        }
        match literal_text(child) {
            Some(value) => {
                if !value.is_empty() {
                    args.push(value);
                }
            }
            None => dropped = true,
        }
    }
    analyze_invocation(
        &normalize_command_name(&raw_name),
        &args,
        dropped,
        depth,
        options,
    )
}

fn analyze_invocation(
    name: &str,
    args: &[String],
    dropped: bool,
    depth: usize,
    options: ParseOptions,
) -> Option<DangerousVerdict> {
    if PRIVILEGE_WRAPPERS.contains(&name) {
        let rest = drop_leading_options(args, PRIVILEGE_VALUE_OPTIONS);
        let Some(inner) = rest.first() else {
            return dropped.then_some(DangerousVerdict::Unanalyzable);
        };
        return analyze_invocation(
            &normalize_command_name(inner),
            &rest[1..],
            dropped,
            depth,
            options,
        );
    }
    if LAUNCH_WRAPPERS.contains(&name) {
        if name == "command" {
            for arg in args {
                if arg == "--" {
                    break;
                }
                if arg == "-" {
                    continue;
                }
                if !arg.starts_with('-') {
                    break;
                }
                if arg.contains('v') || arg.contains('V') {
                    return None;
                }
            }
        }
        let rest = drop_launch_wrapper_operands(name, args);
        let Some(inner) = rest.first() else {
            return dropped.then_some(DangerousVerdict::Unanalyzable);
        };
        return analyze_invocation(
            &normalize_command_name(inner),
            &rest[1..],
            dropped,
            depth,
            options,
        );
    }
    if NESTED_SHELLS.contains(&name) {
        let mut payload_index: Option<usize> = None;
        for (i, arg) in args.iter().enumerate() {
            if arg == "--" {
                break;
            }
            if arg.starts_with('-')
                && arg.len() > 1
                && arg[1..].chars().all(|c| c.is_ascii_alphabetic())
            {
                if arg.contains('c') {
                    payload_index = Some(i + 1);
                }
            } else {
                break;
            }
        }
        let Some(index) = payload_index else {
            return dropped.then_some(DangerousVerdict::Unanalyzable);
        };
        let Some(payload) = args.get(index) else {
            return Some(DangerousVerdict::Unanalyzable);
        };
        if depth >= MAX_NESTED_SHELL_DEPTH {
            return Some(DangerousVerdict::Unanalyzable);
        }
        return analyze_source(payload, depth + 1, options);
    }
    if name == "eval" {
        if args.is_empty() {
            return dropped.then_some(DangerousVerdict::Unanalyzable);
        }
        if dropped || depth >= MAX_NESTED_SHELL_DEPTH {
            return Some(DangerousVerdict::Unanalyzable);
        }
        return analyze_source(&args.join(" "), depth + 1, options);
    }
    if name == "busybox" {
        let Some(applet) = args.first() else {
            return dropped.then_some(DangerousVerdict::Unanalyzable);
        };
        if applet.starts_with('-') {
            return dropped.then_some(DangerousVerdict::Unanalyzable);
        }
        return analyze_invocation(
            &normalize_command_name(applet),
            &args[1..],
            dropped,
            depth,
            options,
        );
    }
    if SIMPLE_DANGEROUS_COMMANDS.contains(&name) || name.starts_with("mkfs.") {
        return Some(DangerousVerdict::Dangerous(name.to_string()));
    }
    if name == "init" || name == "telinit" {
        if args.iter().any(|arg| arg == "0" || arg == "6") {
            return Some(DangerousVerdict::Dangerous(name.to_string()));
        }
        return dropped.then_some(DangerousVerdict::Unanalyzable);
    }
    if name == "systemctl" {
        let rest = drop_leading_options(args, SYSTEMCTL_VALUE_OPTIONS);
        if let Some(subcommand) = rest.first()
            && SYSTEMCTL_DANGEROUS_SUBCOMMANDS.contains(&subcommand.as_str())
        {
            return Some(DangerousVerdict::Dangerous(format!(
                "systemctl {subcommand}"
            )));
        }
        return dropped.then_some(DangerousVerdict::Unanalyzable);
    }
    if name == "dd" {
        for arg in args {
            if let Some(target) = arg.strip_prefix("of=")
                && target.starts_with("/dev/")
                && !DD_SAFE_DEVICE_TARGETS.contains(&target)
            {
                return Some(DangerousVerdict::Dangerous("dd".to_string()));
            }
        }
        return dropped.then_some(DangerousVerdict::Unanalyzable);
    }
    if name == "rm" {
        let mut recursive = false;
        let mut force = false;
        let mut operands: Vec<&String> = Vec::new();
        let mut options_ended = false;
        for arg in args {
            if !options_ended && arg == "--" {
                options_ended = true;
                continue;
            }
            if options_ended {
                operands.push(arg);
                continue;
            }
            if arg == "--recursive" {
                recursive = true;
            } else if arg == "--force" {
                force = true;
            } else if arg.starts_with('-')
                && arg.len() > 1
                && arg[1..].chars().all(|c| c.is_ascii_alphabetic())
            {
                if arg.contains('r') || arg.contains('R') {
                    recursive = true;
                }
                if arg.contains('f') {
                    force = true;
                }
            } else {
                operands.push(arg);
            }
        }
        if recursive && force {
            if !dropped
                && !operands.is_empty()
                && operands.iter().all(|o| is_safe_temp_rm_operand(o))
            {
                return None;
            }
            return Some(DangerousVerdict::Dangerous("rm -rf".to_string()));
        }
        return dropped.then_some(DangerousVerdict::Unanalyzable);
    }
    None
}
