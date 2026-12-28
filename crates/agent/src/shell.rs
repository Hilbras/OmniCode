//! Shell policy for Bash calls: the dangerous-command guard (old
//! `dangerous-command-ask`) and data-only exec-policy rules (old
//! `exec-policy-rule` verdict + prompt passes), plus the sandbox settings the
//! Bash tool wraps commands with.

use std::sync::Arc;

use omnicode_sandbox::SandboxSettings;
use omnicode_shell_policy::{
    DangerousVerdict, ExecDecision, ExecPolicy, MatchReason, analyze_command_line,
    match_exec_policy,
};

/// Verdict of one shell-policy pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellVerdict {
    Allow,
    Ask(String),
    Deny(String),
}

/// Shell policy for the turn: loaded exec policy (optional), the
/// dangerous-command guard toggle, and the resolved sandbox settings.
#[derive(Debug, Clone)]
pub struct ShellPolicy {
    pub exec: Option<ExecPolicy>,
    pub dangerous_guard: bool,
    pub sandbox: Option<Arc<SandboxSettings>>,
    pub shell_path: String,
}

impl Default for ShellPolicy {
    fn default() -> Self {
        Self {
            exec: None,
            dangerous_guard: true,
            sandbox: None,
            shell_path: "/bin/bash".into(),
        }
    }
}

impl ShellPolicy {
    /// A policy with no exec policy and the guard on (old defaults).
    pub fn new() -> Self {
        Self::default()
    }

    /// Verdict pass, run early in the chain (before session approvals):
    /// - dangerous guard: `dangerous` asks in every mode (including yolo);
    ///   `unanalyzable` asks outside yolo.
    /// - exec policy: `forbidden` denies, `allow` approves (and a `hosts`
    ///   amendment denies because network cannot be confined to hosts).
    pub fn verdict(&self, mode: &str, command: &str) -> Option<ShellVerdict> {
        if self.dangerous_guard {
            match analyze_command_line(command) {
                Some(DangerousVerdict::Dangerous(name)) => {
                    return Some(ShellVerdict::Ask(format!(
                        "dangerous command '{name}' — confirm before running"
                    )));
                }
                Some(DangerousVerdict::Unanalyzable) if mode != "yolo" => {
                    return Some(ShellVerdict::Ask(
                        "command could not be analyzed — confirm before running".into(),
                    ));
                }
                _ => {}
            }
        }
        let exec = self.exec.as_ref()?;
        let matched = match_exec_policy(command, exec, true);
        match matched.decision {
            ExecDecision::Forbidden => {
                let reason = match matched.reason {
                    MatchReason::Rule => "rule",
                    MatchReason::Opaque => "opaque",
                    MatchReason::Default => "default",
                };
                Some(ShellVerdict::Deny(format!(
                    "Command refused by exec policy ({reason}): {command}\n\
                     This command is on a forbidden rule. Do not retry it or try to express it \
                     differently; ask the user to change the policy if it should be allowed."
                )))
            }
            ExecDecision::Allow => {
                let hosts = matched
                    .rule
                    .as_ref()
                    .map(|r| r.hosts.clone())
                    .unwrap_or_default();
                if hosts.is_empty() {
                    Some(ShellVerdict::Allow)
                } else {
                    Some(ShellVerdict::Deny(
                        omnicode_sandbox::host_restriction_denial_message(&hosts),
                    ))
                }
            }
            ExecDecision::Prompt | ExecDecision::PromptUser => None,
        }
    }

    /// Prompt pass, run after session approvals: exec-policy `prompt` and
    /// `prompt-user` ask (a session approval for the exact command satisfies
    /// them; the verdict pass above already denied `forbidden`).
    pub fn prompt(&self, command: &str) -> Option<ShellVerdict> {
        let exec = self.exec.as_ref()?;
        let matched = match_exec_policy(command, exec, true);
        match matched.decision {
            ExecDecision::Prompt => Some(ShellVerdict::Ask(format!(
                "exec policy requires confirmation: {command}"
            ))),
            ExecDecision::PromptUser => Some(ShellVerdict::Ask(format!(
                "exec policy requires approval: {command}"
            ))),
            _ => None,
        }
    }
}
