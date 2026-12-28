//! Canonicalization cases (old `commandCanonicalization.test.ts`).

use omnicode_shell_policy::{CanonicalKind, canonical_command_tokens, canonicalize_command};

#[test]
fn simple_commands_tokenize() {
    assert_eq!(
        canonical_command_tokens("git status --short").unwrap(),
        vec!["git", "status", "--short"]
    );
    assert_eq!(
        canonical_command_tokens("CI=1 NODE_ENV=test make build").unwrap(),
        vec!["make", "build"]
    );
}

#[test]
fn shell_wrappers_are_unwrapped() {
    assert_eq!(
        canonical_command_tokens("bash -lc 'git status'").unwrap(),
        vec!["git", "status"]
    );
    assert_eq!(
        canonical_command_tokens("sh -c \"cargo test\"").unwrap(),
        vec!["cargo", "test"]
    );
    let canonical = canonicalize_command("bash -c 'git status'");
    assert_eq!(canonical.canonical, "git status");
    assert_eq!(canonical.kind, CanonicalKind::ShellWrapper);
}

#[test]
fn metacharacters_and_unbalanced_quotes_are_opaque() {
    assert!(canonical_command_tokens("git status && rm -rf /").is_none());
    assert!(canonical_command_tokens("echo \"unbalanced").is_none());
    assert!(canonical_command_tokens("   ").is_none());
    let canonical = canonicalize_command("git status && rm -rf /");
    assert_eq!(canonical.kind, CanonicalKind::Opaque);
    assert!(canonical.canonical.starts_with("opaque:"));
}

#[test]
fn quoted_tokens_are_preserved() {
    assert_eq!(
        canonical_command_tokens("printf 'a b'").unwrap(),
        vec!["printf", "a b"]
    );
    let canonical = canonicalize_command("printf 'a b'");
    assert_eq!(canonical.canonical, "printf 'a b'");
    assert_eq!(canonical.kind, CanonicalKind::Simple);
}
