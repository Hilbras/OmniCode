//! Composable permission policy algebra (spec 0051a).
//!
//! - `Rules`: ordered rules, last match wins; no match falls back to `ask`.
//! - `Override { base, next }`: higher-precedence layer; `next` wins when it
//!   matches, otherwise `base` applies.
//! - `Fallback { base, secondary }`: settles only `Ask` from `base`; `Deny`
//!   and `Allow` are preserved unchanged.
//!
//! Resource matching supports `*`/`?` wildcards. Path actions
//! (`read`, `edit`, `external_directory`) follow case-aware path rules:
//! Windows paths ignore case on every host, POSIX workspace sandboxes
//! (`wrk_...:/...`) stay case-sensitive, and a machine case-insensitivity
//! hook can settle machine-prefixed paths when known. Explicit-only actions
//! (`artifact_publish`) are granted only by an allow rule naming them.

use omnicode_tools::path_policy::{
    is_machine_path_rest, is_path_action, is_windows_path_like, is_workspace_sandbox_id,
    path_namespace,
};

/// Decision lattice for one policy evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PolicyEffect {
    Allow,
    Ask,
    Deny,
}

impl PolicyEffect {
    pub fn as_str(self) -> &'static str {
        match self {
            PolicyEffect::Allow => "allow",
            PolicyEffect::Ask => "ask",
            PolicyEffect::Deny => "deny",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "allow" => Some(PolicyEffect::Allow),
            "ask" => Some(PolicyEffect::Ask),
            "deny" => Some(PolicyEffect::Deny),
            _ => None,
        }
    }
}

/// One `{effect, action, resource}` policy rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyRule {
    pub effect: PolicyEffect,
    pub action: String,
    pub resource: String,
}

impl PolicyRule {
    pub fn new(
        effect: PolicyEffect,
        action: impl Into<String>,
        resource: impl Into<String>,
    ) -> Self {
        Self {
            effect,
            action: action.into(),
            resource: resource.into(),
        }
    }

    pub fn allow(action: impl Into<String>, resource: impl Into<String>) -> Self {
        Self::new(PolicyEffect::Allow, action, resource)
    }

    pub fn ask(action: impl Into<String>, resource: impl Into<String>) -> Self {
        Self::new(PolicyEffect::Ask, action, resource)
    }

    pub fn deny(action: impl Into<String>, resource: impl Into<String>) -> Self {
        Self::new(PolicyEffect::Deny, action, resource)
    }
}

/// Composable permission policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Policy {
    Rules(Vec<PolicyRule>),
    Override {
        base: Box<Policy>,
        next: Box<Policy>,
    },
    Fallback {
        base: Box<Policy>,
        secondary: Box<Policy>,
    },
}

/// Actions only an allow rule naming them grants; blanket wildcard allows
/// answer `ask` for them instead. Deny/ask patterns still apply.
pub const EXPLICIT_ACTIONS: &[&str] = &["artifact_publish"];

/// Machine case-insensitivity hook (`machine` prefix → Some(bool)).
pub type MachineCaseHook<'a> = &'a dyn Fn(&str) -> Option<bool>;

/// Evaluation options for case-aware path matching.
#[derive(Default)]
pub struct EvaluateOptions<'a> {
    /// Whether unprefixed / `local:` paths ignore case when known.
    pub case_insensitive: Option<bool>,
    /// Per-machine OS case-insensitivity when known from its worker hello.
    pub machine_case_insensitive: Option<MachineCaseHook<'a>>,
}

impl<'a> EvaluateOptions<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_case_insensitive(mut self, value: bool) -> Self {
        self.case_insensitive = Some(value);
        self
    }

    pub fn with_machine_case(mut self, hook: MachineCaseHook<'a>) -> Self {
        self.machine_case_insensitive = Some(hook);
        self
    }
}

impl Policy {
    pub fn empty() -> Self {
        Policy::Rules(Vec::new())
    }

    pub fn from_rules(rules: Vec<PolicyRule>) -> Self {
        Policy::Rules(rules)
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Policy::Rules(rules) if rules.is_empty())
    }

    /// Add a higher-precedence rules layer (defaults → agent → session).
    pub fn override_with(self, rules: Vec<PolicyRule>) -> Self {
        if rules.is_empty() {
            return self;
        }
        Self::override_policy(self, Policy::Rules(rules))
    }

    /// Add a higher-precedence policy layer. Adjacent pure rule layers are
    /// concatenated so last-match-wins stays flat and equivalent.
    pub fn override_policy(base: Policy, next: Policy) -> Policy {
        if next.is_empty() {
            return base;
        }
        if base.is_empty() {
            return next;
        }
        match (base, next) {
            (Policy::Rules(mut base_rules), Policy::Rules(next_rules)) => {
                base_rules.extend(next_rules);
                Policy::Rules(base_rules)
            }
            (base, next) => Policy::Override {
                base: Box::new(base),
                next: Box::new(next),
            },
        }
    }

    /// Settle `Ask` from `base` using `secondary`; `Deny`/`Allow` are kept.
    pub fn fallback(base: Policy, secondary: Policy) -> Policy {
        if base.is_empty() {
            return secondary;
        }
        if secondary.is_empty() {
            return base;
        }
        Policy::Fallback {
            base: Box::new(base),
            secondary: Box::new(secondary),
        }
    }

    /// Evaluate one action/resource with default options.
    pub fn evaluate(&self, action: &str, resource: &str) -> PolicyRule {
        self.evaluate_with(action, resource, &EvaluateOptions::default())
    }

    /// Evaluate one action/resource with explicit case options.
    pub fn evaluate_with(
        &self,
        action: &str,
        resource: &str,
        options: &EvaluateOptions<'_>,
    ) -> PolicyRule {
        self.match_rule(action, resource, options)
            .unwrap_or_else(|| PolicyRule::ask(action, "*"))
    }

    /// Evaluate multiple resources under the effect lattice `deny > ask > allow`.
    pub fn evaluate_all(&self, action: &str, resources: &[String]) -> PolicyEffect {
        self.evaluate_all_with(action, resources, &EvaluateOptions::default())
    }

    pub fn evaluate_all_with(
        &self,
        action: &str,
        resources: &[String],
        options: &EvaluateOptions<'_>,
    ) -> PolicyEffect {
        let effects: Vec<PolicyEffect> = resources
            .iter()
            .map(|resource| self.evaluate_with(action, resource, options).effect)
            .collect();
        if effects.contains(&PolicyEffect::Deny) {
            PolicyEffect::Deny
        } else if effects.contains(&PolicyEffect::Ask) {
            PolicyEffect::Ask
        } else {
            PolicyEffect::Allow
        }
    }

    fn match_rule(
        &self,
        action: &str,
        resource: &str,
        options: &EvaluateOptions<'_>,
    ) -> Option<PolicyRule> {
        match self {
            Policy::Rules(rules) => match_last(rules, action, resource, options),
            Policy::Override { base, next } => next
                .match_rule(action, resource, options)
                .or_else(|| base.match_rule(action, resource, options)),
            Policy::Fallback { base, secondary } => {
                let primary = base.match_rule(action, resource, options);
                if let Some(rule) = &primary
                    && rule.effect != PolicyEffect::Ask
                {
                    return primary;
                }
                secondary.match_rule(action, resource, options).or(primary)
            }
        }
    }
}

/// Convenience free function for `Policy::evaluate`.
pub fn evaluate(policy: &Policy, action: &str, resource: &str) -> PolicyRule {
    policy.evaluate(action, resource)
}

/// Convenience free function for `Policy::evaluate_with`.
pub fn evaluate_with(
    policy: &Policy,
    action: &str,
    resource: &str,
    options: &EvaluateOptions<'_>,
) -> PolicyRule {
    policy.evaluate_with(action, resource, options)
}

/// Convenience free function for `Policy::evaluate_all`.
pub fn evaluate_all(policy: &Policy, action: &str, resources: &[String]) -> PolicyEffect {
    policy.evaluate_all(action, resources)
}

/// Whether a rule action matcher applies to `action` (explicit actions
/// reject non-exact allow patterns).
fn matches_action(rule: &PolicyRule, action: &str) -> bool {
    if rule.effect == PolicyEffect::Allow
        && rule.action != action
        && EXPLICIT_ACTIONS.contains(&action)
    {
        return false;
    }
    wildcard_match(action, &rule.action, cfg!(target_os = "windows"))
}

fn match_last(
    rules: &[PolicyRule],
    action: &str,
    resource: &str,
    options: &EvaluateOptions<'_>,
) -> Option<PolicyRule> {
    let ignore_case = ignores_case(action, Some(resource), options);
    rules
        .iter()
        .rev()
        .find(|rule| {
            matches_action(rule, action) && wildcard_match(resource, &rule.resource, ignore_case)
        })
        .cloned()
}

/// Case rule for path actions:
/// - Windows paths (`C:/…`, `//server/…`, `\\server\…`, or namespaced
///   `local:`/machine/`wrk_…:` with a Windows tail) ignore case on any host.
/// - POSIX workspace sandboxes (`wrk_…:/…`) stay case-sensitive everywhere.
/// - Machine-prefixed paths (`machine:/…`, `mac:/…`) use the machine hook
///   when known, then `case_insensitive`, then the host OS default.
pub fn ignores_case(action: &str, resource: Option<&str>, options: &EvaluateOptions<'_>) -> bool {
    if !is_path_action(action) {
        return cfg!(target_os = "windows");
    }
    if let Some(resource) = resource {
        if is_windows_path_like(resource) {
            return true;
        }
        if let Some((prefix, rest)) = path_namespace(resource) {
            if is_workspace_sandbox_id(prefix) {
                return false;
            }
            if prefix != "local" && is_machine_path_rest(rest) {
                if let Some(hook) = options.machine_case_insensitive
                    && let Some(value) = hook(prefix)
                {
                    return value;
                }
                if let Some(value) = options.case_insensitive {
                    return value;
                }
                return cfg!(any(target_os = "macos", target_os = "windows"));
            }
        }
    }
    options
        .case_insensitive
        .unwrap_or(cfg!(any(target_os = "macos", target_os = "windows")))
}

/// Match `input` against a `*`/`?` wildcard pattern. Backslashes normalize to
/// `/` on both sides so Windows paths match their forward-slash rules.
pub fn wildcard_match(input: &str, pattern: &str, ignore_case: bool) -> bool {
    let input = normalize_wildcard(input, ignore_case);
    let pattern = normalize_wildcard(pattern, ignore_case);
    let input: Vec<char> = input.chars().collect();
    let pattern: Vec<char> = pattern.chars().collect();
    let mut i = 0usize;
    let mut j = 0usize;
    let mut star: Option<usize> = None;
    let mut star_input = 0usize;
    while i < input.len() {
        if j < pattern.len() && (pattern[j] == '?' || pattern[j] == input[i]) {
            i += 1;
            j += 1;
        } else if j < pattern.len() && pattern[j] == '*' {
            star = Some(j);
            star_input = i;
            j += 1;
        } else if let Some(star_index) = star {
            star_input += 1;
            i = star_input;
            j = star_index + 1;
        } else {
            return false;
        }
    }
    while j < pattern.len() && pattern[j] == '*' {
        j += 1;
    }
    j == pattern.len()
}

fn normalize_wildcard(text: &str, ignore_case: bool) -> String {
    let mut out: String = text
        .chars()
        .map(|ch| if ch == '\\' { '/' } else { ch })
        .collect();
    if ignore_case {
        out = out.to_ascii_lowercase();
    }
    out
}
