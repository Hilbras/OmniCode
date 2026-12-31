//! Matcher filtering, command dedupe and decision resolution across hooks.

use std::collections::BTreeSet;

use crate::types::{HookDecision, HookDef, HookEvent, HookResult};

/// Whether a matcher pattern matches the event target. Empty matcher matches
/// everything; an invalid regex never matches.
pub fn matches(pattern: Option<&str>, value: &str) -> bool {
    let Some(pattern) = pattern else { return true };
    if pattern.is_empty() {
        return true;
    }
    match regex::Regex::new(pattern) {
        Ok(regex) => regex.is_match(value),
        Err(_) => false,
    }
}

/// Matching hooks for one event/target, deduped by identical command.
pub fn select_hooks<'a>(
    defs: &'a [HookDef],
    event: HookEvent,
    matcher_value: &str,
) -> Vec<&'a HookDef> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for def in defs.iter().filter(|def| def.event == event) {
        if !matches(def.matcher.as_deref(), matcher_value) {
            continue;
        }
        // Dedupe by command + cwd + env: a plugin hook sharing a command with a
        // config hook must never suppress the user's own hook (different cwd
        // and OMNICODE_PLUGIN_ROOT env).
        let key = format!(
            "{}\u{0}{}\u{0}{:?}",
            def.command,
            def.cwd
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            def.env
        );
        if !seen.insert(key) {
            continue;
        }
        out.push(def);
    }
    out
}

/// Resolve one decision across all hook results: block wins over approve;
/// an empty block reason gets the pinned default `Blocked by <event> hook`.
pub fn resolve_decision(event: HookEvent, results: &[HookResult]) -> Option<HookDecision> {
    let block = results
        .iter()
        .find(|result| result.action == crate::types::HookAction::Block);
    if let Some(block) = block {
        let reason = block
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .map(str::to_string)
            .or_else(|| {
                block
                    .message
                    .as_deref()
                    .map(str::trim)
                    .filter(|reason| !reason.is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| format!("Blocked by {event} hook"));
        return Some(HookDecision::Block { reason });
    }
    let approve = results
        .iter()
        .find(|result| result.action == crate::types::HookAction::Approve);
    if let Some(approve) = approve {
        let reason = approve
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .map(str::to_string);
        return Some(HookDecision::Approve { reason });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::HookAction;

    #[test]
    fn matcher_semantics() {
        assert!(matches(None, "anything"));
        assert!(matches(Some(""), "anything"));
        assert!(matches(Some("Bash|Write"), "Bash"));
        assert!(!matches(Some("Bash|Write"), "Read"));
        assert!(!matches(Some("("), "Bash"));
    }

    #[test]
    fn select_dedupes_identical_commands() {
        let defs = vec![
            HookDef::new(HookEvent::PreToolUse, "echo 1").with_matcher("Bash"),
            HookDef::new(HookEvent::PreToolUse, "echo 1").with_matcher("Bash|Read"),
            HookDef::new(HookEvent::PreToolUse, "echo 2").with_matcher("Bash"),
            HookDef::new(HookEvent::Stop, "echo 3"),
        ];
        let selected = select_hooks(&defs, HookEvent::PreToolUse, "Bash");
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].command, "echo 1");
        assert_eq!(selected[1].command, "echo 2");
    }

    #[test]
    fn block_wins_over_approve_and_defaults_reason() {
        let results = vec![
            HookResult {
                action: HookAction::Approve,
                reason: Some("ok".into()),
                ..Default::default()
            },
            HookResult {
                action: HookAction::Block,
                ..Default::default()
            },
        ];
        assert_eq!(
            resolve_decision(HookEvent::PreToolUse, &results),
            Some(HookDecision::Block {
                reason: "Blocked by PreToolUse hook".into()
            })
        );
        let approve_only = vec![HookResult {
            action: HookAction::Approve,
            reason: Some("org policy".into()),
            ..Default::default()
        }];
        assert_eq!(
            resolve_decision(HookEvent::PreToolUse, &approve_only),
            Some(HookDecision::Approve {
                reason: Some("org policy".into())
            })
        );
        assert_eq!(resolve_decision(HookEvent::Stop, &[]), None);
    }
}
