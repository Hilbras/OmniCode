//! Exec-policy rules (old `execPolicy.ts` + `execPolicyLoader.ts`): a
//! data-only, load-time-checked description of which command prefixes are
//! allowed, prompted, or forbidden.
//!
//! Matching is deliberately conservative: a command that cannot be tokenized
//! as a simple invocation matches only an explicit `opaque` decision, never a
//! fall-through allow; the most specific rule wins; sticky rules win ties.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::canonical::{canonical_token_text, exec_policy_argv};
use crate::exec_policy_load::{as_decision, compile_rule, verify_examples};
use crate::parse::{ParseOptions, is_simple_invocation};

/// Exec decision (old `ExecDecision`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExecDecision {
    Allow,
    Prompt,
    #[serde(rename = "prompt-user")]
    PromptUser,
    Forbidden,
}

impl ExecDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Prompt => "prompt",
            Self::PromptUser => "prompt-user",
            Self::Forbidden => "forbidden",
        }
    }
}

/// Rule spec as written in the JSON policy file (old `ExecRuleSpec`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecRuleSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<PrefixSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<Vec<String>>,
    pub decision: ExecDecision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosts: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticky: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub examples: Vec<ExecRuleExample>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A prefix may be a string or a list of strings (old `string | (string | string[])[]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PrefixSpec {
    One(String),
    Many(Vec<PrefixPart>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PrefixPart {
    Text(String),
    Tokens(Vec<String>),
}

/// One example attached to a rule (old `ExecRuleExample`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecRuleExample {
    pub command: String,
    pub matches: bool,
}

/// Policy file (old `ExecPolicyFile`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecPolicyFile {
    pub version: u32,
    pub rules: Vec<ExecRuleSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opaque: Option<ExecDecision>,
}

/// Compiled rule (old `CompiledExecRule`).
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledExecRule {
    pub decision: ExecDecision,
    pub sticky: bool,
    pub hosts: Vec<String>,
    pub spec: ExecRuleSpec,
    pub alternative_depth: usize,
    pub prefix_argv: Vec<String>,
    pub alternatives: Vec<Vec<String>>,
}

/// Loaded policy (old `ExecPolicy`).
#[derive(Debug, Clone, PartialEq)]
pub struct ExecPolicy {
    pub rules: Vec<CompiledExecRule>,
    pub opaque: ExecDecision,
}

/// Load error carrying the policy path (old `ExecPolicyLoadError`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{path}: {message}")]
pub struct ExecPolicyLoadError {
    pub path: String,
    pub message: String,
}

impl ExecPolicyLoadError {
    pub(crate) fn new(path: &str, message: impl Into<String>) -> Self {
        Self {
            path: path.to_string(),
            message: message.into(),
        }
    }
}

/// Deny-by-default policy: every command is forbidden until a rule allows it.
pub fn empty_exec_policy() -> ExecPolicy {
    ExecPolicy {
        rules: Vec::new(),
        opaque: ExecDecision::Forbidden,
    }
}

/// Why a decision was produced (old `reason: 'rule' | 'opaque' | 'default'`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchReason {
    Rule,
    Opaque,
    Default,
}

/// One exec-policy match (old `ExecMatchResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct ExecMatch {
    pub decision: ExecDecision,
    pub rule: Option<CompiledExecRule>,
    pub reason: MatchReason,
}

/// Parse + validate a policy document (old `loadExecPolicy`).
pub fn load_exec_policy(
    source: &serde_json::Value,
    path: &str,
) -> Result<ExecPolicy, ExecPolicyLoadError> {
    let Some(obj) = source.as_object() else {
        return Err(ExecPolicyLoadError::new(path, "policy must be an object"));
    };
    if obj.get("version").and_then(|v| v.as_u64()) != Some(1) {
        return Err(ExecPolicyLoadError::new(path, "version must be 1"));
    }
    let Some(raw_rules) = obj.get("rules").and_then(|v| v.as_array()) else {
        return Err(ExecPolicyLoadError::new(path, "rules must be an array"));
    };
    let opaque = match obj.get("opaque") {
        None | Some(serde_json::Value::Null) => ExecDecision::Forbidden,
        Some(value) => as_decision(value, path, "opaque")?,
    };
    let mut rules = Vec::with_capacity(raw_rules.len());
    for (index, raw) in raw_rules.iter().enumerate() {
        rules.push(compile_rule(raw, &format!("{path}.rules[{index}]"))?);
    }
    let policy = ExecPolicy { rules, opaque };
    for (index, rule) in policy.rules.iter().enumerate() {
        verify_examples(rule, &format!("{path}.rules[{index}]"), opaque, &policy)?;
    }
    Ok(policy)
}
pub(crate) fn resolve_argv(command: &str, use_parser: bool) -> Option<Vec<String>> {
    if has_shell_metacharacters(command) {
        return None;
    }
    let argv = exec_policy_argv(command)?;
    if use_parser && !is_simple_invocation(command, ParseOptions::default()) {
        return None;
    }
    Some(argv)
}

fn has_shell_metacharacters(command: &str) -> bool {
    command.chars().any(|c| {
        matches!(
            c,
            '|' | '&' | ';' | '<' | '>' | '(' | ')' | '`' | '$' | '\n'
        )
    })
}

/// Match a command against a policy (old `matchExecPolicy`).
pub fn match_exec_policy(command: &str, policy: &ExecPolicy, use_parser: bool) -> ExecMatch {
    let Some(argv) = resolve_argv(command, use_parser) else {
        return ExecMatch {
            decision: policy.opaque,
            rule: None,
            reason: MatchReason::Opaque,
        };
    };
    if argv.is_empty() {
        return ExecMatch {
            decision: policy.opaque,
            rule: None,
            reason: MatchReason::Opaque,
        };
    }
    let normalized: Vec<String> = argv.iter().map(|t| canonical_token_text(t)).collect();
    let executable = normalized.first().cloned().unwrap_or_default();
    let mut best: Option<(&CompiledExecRule, usize)> = None;
    for rule in &policy.rules {
        let Some(specificity) = match_specificity(rule, &executable, &normalized) else {
            continue;
        };
        match best {
            None => best = Some((rule, specificity)),
            Some((best_rule, best_spec)) => {
                if specificity > best_spec
                    || (specificity == best_spec && rule.sticky && !best_rule.sticky)
                {
                    best = Some((rule, specificity));
                }
            }
        }
    }
    match best {
        Some((rule, _)) => ExecMatch {
            decision: rule.decision,
            rule: Some(rule.clone()),
            reason: MatchReason::Rule,
        },
        None => ExecMatch {
            decision: ExecDecision::PromptUser,
            rule: None,
            reason: MatchReason::Default,
        },
    }
}

pub(crate) fn match_specificity(
    rule: &CompiledExecRule,
    executable: &str,
    argv: &[String],
) -> Option<usize> {
    for alternative in &rule.alternatives {
        if alternative.len() > argv.len() {
            continue;
        }
        if starts_with(argv, alternative) {
            return Some(1_000 + alternative.len());
        }
    }
    if !rule.prefix_argv.is_empty() && starts_with(argv, &rule.prefix_argv) {
        if rule.prefix_argv.first().map(String::as_str) != Some(executable) {
            return None;
        }
        return Some(rule.prefix_argv.len());
    }
    None
}

fn starts_with(argv: &[String], prefix: &[String]) -> bool {
    if prefix.is_empty() || prefix.len() > argv.len() {
        return false;
    }
    argv.iter().zip(prefix.iter()).all(|(a, b)| a == b)
}

/// Read + load a policy JSON file (old `readExecPolicyFile`).
pub fn read_exec_policy_file(path: &std::path::Path) -> Result<ExecPolicy, ExecPolicyLoadError> {
    let path_str = path.to_string_lossy().to_string();
    let text = std::fs::read_to_string(path)
        .map_err(|e| ExecPolicyLoadError::new(&path_str, format!("cannot be read: {e}")))?;
    let parsed: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| ExecPolicyLoadError::new(&path_str, format!("is not valid JSON: {e}")))?;
    load_exec_policy(&parsed, &path_str)
}

/// Resolve a configured policy path in operator-controlled space only
/// (old `resolveExecPolicyPath`): `~` expands to the OS home and a relative
/// path resolves against the Omnicode home, never the workspace.
pub fn resolve_exec_policy_path(
    configured: &str,
    home_dir: &std::path::Path,
    os_home: &std::path::Path,
) -> std::path::PathBuf {
    if configured == "~" {
        return os_home.to_path_buf();
    }
    if let Some(rest) = configured.strip_prefix("~/") {
        return os_home.join(rest);
    }
    let path = std::path::Path::new(configured);
    if path.is_absolute() {
        return path.to_path_buf();
    }
    home_dir.join(configured)
}

/// Host amendment helpers (old `EXEC_POLICY_ALLOWED_HOSTS_KEY`).
pub const EXEC_POLICY_ALLOWED_HOSTS_KEY: &str = "execPolicyAllowedHosts";

/// Read a well-formed hosts amendment from execution metadata.
pub fn exec_policy_allowed_hosts_from_metadata(
    metadata: &serde_json::Value,
) -> Option<Vec<String>> {
    let hosts = metadata.get(EXEC_POLICY_ALLOWED_HOSTS_KEY)?.as_array()?;
    if hosts.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(hosts.len());
    for host in hosts {
        let text = host.as_str()?;
        if text.is_empty() {
            return None;
        }
        out.push(text.to_string());
    }
    Some(out)
}

/// Map a host map of rule decisions to a compact summary (used by tests and
/// the TUI to describe a loaded policy).
pub fn summarize_policy(policy: &ExecPolicy) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for rule in &policy.rules {
        *counts
            .entry(rule.decision.as_str().to_string())
            .or_insert(0) += 1;
    }
    counts
}
