//! Per-call permission decisions: path-aware policy, action fingerprints, and
//! the mode table (old engine `permissionPolicy` + `approvalFloors`).
//!
//! - `manual` ("Always Ask"): builtin read-only tools run; everything else asks.
//! - `auto` ("Ask When Needed"): routine edits and session tools run; risky
//!   actions, external side effects, sensitive files, and writes outside the
//!   workspace ask first.
//! - `yolo` ("Never Ask"): everything runs except hard-denied paths.
//!
//! Decisions are composed through the [`crate::policy_algebra`] layers: mode
//! defaults, path/safety override layer, and fingerprint-based session
//! approvals as an ask-settling fallback (never overriding deny/allow). A
//! session approval ("Approve for this session") is keyed by the action
//! fingerprint (tool + args), never by tool name alone.

use std::collections::BTreeSet;

use omnicode_tools::contract::{FileOp, ToolAccess, ToolMeta, ToolSource};
use omnicode_tools::path_policy::{PathPolicy, PathVerdict};
use serde_json::Value;

use crate::AgentConfig;
use crate::policy_algebra::{Policy, PolicyEffect, PolicyRule};

/// Policy decision for a tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Allow,
    Ask,
    Deny,
}

/// Why a call got escalated (shown to the model/user alongside the action).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallDecision {
    pub permission: Permission,
    pub reason: Option<String>,
    /// The Ask came from a safety escalation (sensitive file, outside write,
    /// unrestricted file access), not from the mode default. Shell-policy
    /// `allow` verdicts may relax the mode default but never this.
    pub safety_ask: bool,
}

impl CallDecision {
    fn allow() -> Self {
        Self {
            permission: Permission::Allow,
            reason: None,
            safety_ask: false,
        }
    }
    fn ask_safety(reason: impl Into<String>) -> Self {
        Self {
            permission: Permission::Ask,
            reason: Some(reason.into()),
            safety_ask: true,
        }
    }
    fn deny(reason: impl Into<String>) -> Self {
        Self {
            permission: Permission::Deny,
            reason: Some(reason.into()),
            safety_ask: false,
        }
    }
}

/// Resolve the path policy for a turn from config.
pub(crate) fn policy_for(config: &AgentConfig) -> std::sync::Arc<PathPolicy> {
    let home = config
        .home
        .clone()
        .or_else(|| std::env::var_os("HOME").map(std::path::PathBuf::from))
        .unwrap_or_else(|| std::path::PathBuf::from("/"));
    std::sync::Arc::new(
        PathPolicy::new(config.cwd.clone(), home, &config.hard_deny)
            .with_additional_roots(config.additional_dirs.clone()),
    )
}

/// Stable approval key for one exact action: `Bash:<command>` or
/// `<tool>:<canonical json args>`.
pub fn action_fingerprint(tool: &str, args: &Value) -> String {
    if tool == "Bash"
        && let Some(command) = args.get("command").and_then(|v| v.as_str())
    {
        let cwd = args
            .get("cwd")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty());
        return match cwd {
            Some(cwd) => format!("Bash[{cwd}]:{}", command.trim()),
            None => format!("Bash:{}", command.trim()),
        };
    }
    let json = serde_json::to_string(args).unwrap_or_else(|_| "null".to_string());
    format!("{tool}:{json}")
}

/// Mode-only permission table (no path knowledge).
pub fn permission_for(mode: &str, meta: &ToolMeta) -> Permission {
    // Exiting plan mode asks for approval in Always Ask / Ask When Needed;
    // only Never Ask (yolo) auto-approves it (old `ExitPlanModeReview`).
    if meta.name == "ExitPlanMode" {
        return if mode == "yolo" {
            Permission::Allow
        } else {
            Permission::Ask
        };
    }
    match mode {
        "yolo" => Permission::Allow,
        "manual" => {
            // Only builtin read-only tools may auto-run; a third-party MCP tool
            // claiming readOnlyHint is untrusted display metadata.
            if meta.read_only && meta.source == ToolSource::Builtin {
                Permission::Allow
            } else {
                Permission::Ask
            }
        }
        _ => match meta.side_effect {
            omnicode_tools::SideEffect::None
            | omnicode_tools::SideEffect::Session
            | omnicode_tools::SideEffect::Workspace => Permission::Allow,
            omnicode_tools::SideEffect::External | omnicode_tools::SideEffect::All => {
                Permission::Ask
            }
        },
    }
}

/// Full policy decision for one call: hard-deny, sensitive-file and
/// out-of-workspace escalation, then fingerprint-based session approval.
pub fn decide_call(
    mode: &str,
    meta: &ToolMeta,
    args: &Value,
    accesses: &[ToolAccess],
    approved: &BTreeSet<String>,
    policy: &PathPolicy,
) -> CallDecision {
    let yolo = mode == "yolo";
    let mut sensitive: Option<String> = None;
    let mut outside_write: Option<String> = None;
    let mut all_access = false;

    for access in accesses {
        match access {
            ToolAccess::All => all_access = true,
            ToolAccess::File { op, path, .. } => match policy.check(path) {
                PathVerdict::HardDenied => {
                    return CallDecision::deny(format!(
                        "path '{path}' is blocked by the hard-deny policy"
                    ));
                }
                PathVerdict::Sensitive => {
                    if sensitive.is_none() {
                        sensitive = Some(path.clone());
                    }
                }
                PathVerdict::Outside => {
                    if matches!(op, FileOp::Write | FileOp::ReadWrite) && outside_write.is_none() {
                        outside_write = Some(path.clone());
                    }
                }
                PathVerdict::Inside => {}
            },
        }
    }

    if meta.name == "Bash"
        && let Some(command) = args.get("command").and_then(|v| v.as_str())
    {
        if let Some(token) = policy.command_hard_denied(command) {
            return CallDecision::deny(format!("command touches hard-denied path '{token}'"));
        }
        if sensitive.is_none() && policy.command_touches_sensitive(command) {
            sensitive = Some("sensitive file in command".to_string());
        }
    }

    let fingerprint = action_fingerprint(&meta.name, args);
    let base = permission_for(mode, meta);

    // Algebra layers: mode defaults → path/safety override → saved-approval
    // fallback (settles Ask only; Deny/Allow are preserved).
    let action = meta.name.as_str();
    let mut base_policy =
        Policy::from_rules(vec![PolicyRule::new(policy_effect(base), action, "*")]);
    if base != Permission::Deny && !yolo {
        let mut safety_rules = Vec::new();
        if all_access
            && meta.side_effect == omnicode_tools::SideEffect::Workspace
            && meta.name != "Bash"
        {
            safety_rules.push(PolicyRule::ask(action, fingerprint.as_str()));
        }
        if outside_write.is_some() {
            safety_rules.push(PolicyRule::ask(action, fingerprint.as_str()));
        }
        if sensitive.is_some() {
            safety_rules.push(PolicyRule::ask(action, fingerprint.as_str()));
        }
        base_policy = base_policy.override_with(safety_rules);
    }
    if approved.contains(&fingerprint) {
        let saved = Policy::from_rules(vec![PolicyRule::allow(action, fingerprint.as_str())]);
        base_policy = Policy::fallback(base_policy, saved);
    }
    let evaluated = base_policy.evaluate(action, &fingerprint);
    match evaluated.effect {
        PolicyEffect::Allow => CallDecision::allow(),
        PolicyEffect::Deny => {
            CallDecision::deny(format!("tool '{}' is denied by policy", meta.name))
        }
        PolicyEffect::Ask => {
            if let Some(path) = sensitive {
                return CallDecision::ask_safety(format!("sensitive file '{path}'"));
            }
            if let Some(path) = outside_write {
                return CallDecision::ask_safety(format!("write outside the workspace: '{path}'"));
            }
            if all_access
                && meta.side_effect == omnicode_tools::SideEffect::Workspace
                && meta.name != "Bash"
                && !yolo
            {
                return CallDecision::ask_safety(format!(
                    "{} has unrestricted file access",
                    meta.name
                ));
            }
            CallDecision {
                permission: Permission::Ask,
                reason: None,
                safety_ask: false,
            }
        }
    }
}

fn policy_effect(permission: Permission) -> PolicyEffect {
    match permission {
        Permission::Allow => PolicyEffect::Allow,
        Permission::Ask => PolicyEffect::Ask,
        Permission::Deny => PolicyEffect::Deny,
    }
}

/// Side-effect-free preview of the permission decision for one tool call
/// (same algebra and inputs as [`decide_call`]).
pub fn preview_call(
    mode: &str,
    meta: &ToolMeta,
    args: &Value,
    accesses: &[ToolAccess],
    approved: &BTreeSet<String>,
    policy: &PathPolicy,
) -> CallDecision {
    decide_call(mode, meta, args, accesses, approved, policy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn meta(name: &str) -> ToolMeta {
        let mut m = ToolMeta::new(name, "d", json!({"type": "object"}));
        if name == "Bash" {
            m.side_effect = omnicode_tools::SideEffect::All;
        }
        m
    }

    #[test]
    fn fingerprint_keys_bash_by_command_and_others_by_args() {
        assert_eq!(
            action_fingerprint("Bash", &json!({"command": "ls"})),
            "Bash:ls"
        );
        assert_eq!(
            action_fingerprint("Read", &json!({"path": "a"})),
            "Read:{\"path\":\"a\"}"
        );
        assert_ne!(
            action_fingerprint("Bash", &json!({"command": "ls"})),
            action_fingerprint("Bash", &json!({"command": "rm -rf /"}))
        );
    }

    #[test]
    fn manual_auto_allows_only_builtin_read_only() {
        let mut m = meta("Read");
        m.read_only = true;
        assert_eq!(permission_for("manual", &m), Permission::Allow);
        let mut mcp = meta("mcp__srv__x");
        mcp.read_only = true;
        mcp.source = ToolSource::Mcp {
            server: "srv".into(),
        };
        assert_eq!(permission_for("manual", &mcp), Permission::Ask);
    }

    #[test]
    fn decide_call_denies_hard_deny_in_yolo() {
        let policy = PathPolicy::new("/ws", "/home/u", &["**/.env".to_string()]);
        let m = meta("Write");
        let d = decide_call(
            "yolo",
            &m,
            &json!({"path": ".env"}),
            &[ToolAccess::write(".env")],
            &BTreeSet::new(),
            &policy,
        );
        assert_eq!(d.permission, Permission::Deny);
    }

    #[test]
    fn decide_call_asks_for_outside_write_and_sensitive_read() {
        let policy = PathPolicy::new("/ws", "/home/u", &[]);
        let m = meta("Write");
        let outside = decide_call(
            "auto",
            &m,
            &json!({"path": "/tmp/x"}),
            &[ToolAccess::write("/tmp/x")],
            &BTreeSet::new(),
            &policy,
        );
        assert_eq!(outside.permission, Permission::Ask);
        let inside = decide_call(
            "auto",
            &m,
            &json!({"path": "src/x.rs"}),
            &[ToolAccess::write("src/x.rs")],
            &BTreeSet::new(),
            &policy,
        );
        assert_eq!(inside.permission, Permission::Allow);

        let read = meta("Read");
        let sensitive = decide_call(
            "auto",
            &read,
            &json!({"path": "/home/u/x/id_rsa"}),
            &[ToolAccess::read("/home/u/x/id_rsa")],
            &BTreeSet::new(),
            &policy,
        );
        assert_eq!(sensitive.permission, Permission::Ask);
    }

    #[test]
    fn session_approval_matches_exact_fingerprint_only() {
        let policy = PathPolicy::new("/ws", "/home/u", &[]);
        let m = meta("Bash");
        let mut approved = BTreeSet::new();
        approved.insert("Bash:printf one".to_string());
        let same = decide_call(
            "auto",
            &m,
            &json!({"command": "printf one"}),
            &[ToolAccess::All],
            &approved,
            &policy,
        );
        assert_eq!(same.permission, Permission::Allow);
        let other = decide_call(
            "auto",
            &m,
            &json!({"command": "printf two"}),
            &[ToolAccess::All],
            &approved,
            &policy,
        );
        assert_eq!(other.permission, Permission::Ask);
    }
}
