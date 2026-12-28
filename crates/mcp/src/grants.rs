//! MCP grant rules with ambiguity closure (from the old `grantAmbiguity.ts`).
//!
//! A grant is `{server_pattern, tool_pattern, decision: allow|ask|deny}`.
//! - A **deny** applies to every matching claimant (deny always wins).
//! - An **allow/ask** grant is honoured only when exactly ONE server claims the
//!   rule; when several servers match the same rule, the grant is refused
//!   (`Ambiguous`) so an allow can never be widened by a look-alike server.

use serde::{Deserialize, Serialize};

/// Decision for a matched rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

/// One grant rule. Patterns are simple `*` globs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantRule {
    pub server: String,
    pub tool: String,
    pub decision: Decision,
}

/// Outcome of evaluating rules for a (server, tool) call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Evaluation {
    Allow,
    Ask,
    Deny,
    /// An allow/ask rule matched more than one candidate server → refuse.
    Ambiguous {
        rule: GrantRule,
        claimants: Vec<String>,
    },
    /// No rule matched → default.
    Unmatched,
}

/// Evaluate `rules` for a concrete `(server, tool)`.
/// `claimants` is the list of servers that could own this tool name; pass
/// `vec![server]` when unknown.
pub fn evaluate(rules: &[GrantRule], server: &str, tool: &str, claimants: &[String]) -> Evaluation {
    let mut best: Option<&GrantRule> = None;
    for rule in rules {
        if !glob_match(&rule.server, server) || !glob_match(&rule.tool, tool) {
            continue;
        }
        if rule.decision == Decision::Deny {
            return Evaluation::Deny;
        }
        let matching_claimants: Vec<String> = claimants
            .iter()
            .filter(|c| glob_match(&rule.server, c))
            .cloned()
            .collect();
        if matching_claimants.len() > 1 {
            return Evaluation::Ambiguous {
                rule: rule.clone(),
                claimants: matching_claimants,
            };
        }
        best = Some(rule);
    }
    match best {
        Some(r) if r.decision == Decision::Allow => Evaluation::Allow,
        Some(_) => Evaluation::Ask,
        None => Evaluation::Unmatched,
    }
}

/// Whether a server name is allowed by a rule pattern (`*` glob, no regex).
pub fn glob_match(pattern: &str, value: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let v: Vec<char> = value.chars().collect();
    let (m, n) = (p.len(), v.len());
    // dp[j] = pattern prefix matches value[:j]
    let mut dp = vec![false; n + 1];
    dp[0] = true;
    for i in 1..=m {
        let mut next = vec![false; n + 1];
        if p[i - 1] == '*' {
            next[0] = dp[0];
            for j in 1..=n {
                next[j] = dp[j] || next[j - 1];
            }
        } else {
            for j in 1..=n {
                next[j] = dp[j - 1] && (p[i - 1] == '?' || p[i - 1] == v[j - 1]);
            }
        }
        dp = next;
    }
    dp[n]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(server: &str, tool: &str, decision: Decision) -> GrantRule {
        GrantRule {
            server: server.into(),
            tool: tool.into(),
            decision,
        }
    }

    #[test]
    fn glob_matching() {
        assert!(glob_match("*", "x"));
        assert!(glob_match("git*", "github"));
        assert!(glob_match("github", "github"));
        assert!(!glob_match("github", "gitlab"));
        assert!(glob_match("*hub", "github"));
        assert!(glob_match("a*b*c", "axxbxxc"));
        assert!(!glob_match("a*b*c", "axxbxxd"));
    }

    #[test]
    fn deny_always_wins_even_when_ambiguous() {
        let rules = vec![
            rule("github", "delete_*", Decision::Deny),
            rule("*", "*", Decision::Allow),
        ];
        assert_eq!(
            evaluate(&rules, "github", "delete_repo", &["github".into()]),
            Evaluation::Deny
        );
    }

    #[test]
    fn ambiguous_allow_is_refused() {
        let rules = vec![rule("git*", "list_*", Decision::Allow)];
        let claimants = vec!["github".to_string(), "gitlab".to_string()];
        match evaluate(&rules, "github", "list_issues", &claimants) {
            Evaluation::Ambiguous { claimants, .. } => assert_eq!(claimants.len(), 2),
            other => panic!("expected ambiguous, got {other:?}"),
        }
        // single claimant → allow
        assert_eq!(
            evaluate(&rules, "github", "list_issues", &["github".into()]),
            Evaluation::Allow
        );
    }

    #[test]
    fn unmatched_and_ask() {
        let rules = vec![rule("github", "push_*", Decision::Ask)];
        assert_eq!(
            evaluate(&rules, "github", "push_file", &["github".into()]),
            Evaluation::Ask
        );
        assert_eq!(
            evaluate(&rules, "other", "x", &["other".into()]),
            Evaluation::Unmatched
        );
    }
}
