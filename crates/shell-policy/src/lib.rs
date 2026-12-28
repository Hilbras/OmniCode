//! OmniCode shell policy — bash AST parsing, the dangerous-command guard, and
//! data-only exec-policy rules (old `bashParser`, `dangerous-command-ask`,
//! `execPolicy`, `commandCanonicalization`).

pub mod canonical;
pub mod dangerous;
mod dangerous_support;
pub mod exec_policy;
mod exec_policy_load;
pub mod grammar;
pub mod parse;

pub use canonical::{
    CanonicalCommand, CanonicalKind, canonical_command_tokens, canonical_token_text,
    canonicalize_command, exec_policy_argv, split_canonical,
};
pub use dangerous::{DangerousVerdict, analyze_command_line};
pub use exec_policy::{
    CompiledExecRule, EXEC_POLICY_ALLOWED_HOSTS_KEY, ExecDecision, ExecMatch, ExecPolicy,
    ExecPolicyFile, ExecPolicyLoadError, ExecRuleExample, ExecRuleSpec, MatchReason,
    empty_exec_policy, exec_policy_allowed_hosts_from_metadata, load_exec_policy,
    match_exec_policy, read_exec_policy_file, resolve_exec_policy_path, summarize_policy,
};
pub use parse::{
    ParseOptions, ParseResult, ParsedCommand, ParsedNode, is_simple_invocation, parse_bash,
};

/// Environment variable disabling the dangerous-command guard
/// (old `OMNICODE_DANGEROUS_COMMAND_GUARD`).
pub const DANGEROUS_COMMAND_GUARD_ENV: &str = "OMNICODE_DANGEROUS_COMMAND_GUARD";

/// Whether the dangerous-command guard is enabled (old
/// `isDangerousCommandGuardEnabled`; default true, env `false` disables).
pub fn dangerous_guard_enabled(env: &[(String, String)]) -> bool {
    !matches!(
        env.iter().find(|(k, _)| k == DANGEROUS_COMMAND_GUARD_ENV),
        Some((_, v)) if v.trim() == "false"
    )
}
