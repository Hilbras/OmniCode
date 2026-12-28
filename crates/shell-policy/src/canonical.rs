//! Command canonicalization (old `commandCanonicalization.ts`): tokenize a
//! simple command, unwrap `bash -c` shell wrappers and safe env prefixes, and
//! report opaque commands (metacharacters / unbalanced quotes) as `opaque`.

const SAFE_ENV_PREFIX: &[&str] = &["CI", "NODE_ENV", "NO_COLOR", "FORCE_COLOR", "TERM", "LANG"];
const SHELLS: &[&str] = &[
    "bash",
    "sh",
    "zsh",
    "dash",
    "/bin/bash",
    "/bin/sh",
    "/bin/zsh",
    "/usr/bin/bash",
    "/usr/bin/sh",
];

/// Kind of a canonical command (old `CanonicalCommandKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanonicalKind {
    Simple,
    ShellWrapper,
    Opaque,
}

/// Canonical command result (old `CanonicalCommand`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalCommand {
    pub canonical: String,
    pub kind: CanonicalKind,
}

fn is_safe_env_prefix(token: &str) -> bool {
    let Some((name, _)) = token.split_once('=') else {
        return false;
    };
    if SAFE_ENV_PREFIX.contains(&name) {
        return true;
    }
    let rest = name.strip_prefix("LC_").unwrap_or("");
    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn has_shell_meta(command: &str) -> bool {
    command
        .chars()
        .any(|c| matches!(c, '|' | '&' | ';' | '<' | '>' | '(' | ')' | '`' | '$'))
}

fn tokenize(command: &str) -> Option<Vec<String>> {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaping = false;
    for ch in command.chars() {
        if escaping {
            current.push(ch);
            escaping = false;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaping = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                current.push(ch);
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            continue;
        }
        if ch.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(ch);
    }
    if escaping || quote.is_some() {
        return None;
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    Some(tokens)
}

fn quote_token(token: &str) -> String {
    let safe = !token.is_empty()
        && token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:@%+=,".contains(c));
    if safe {
        token.to_string()
    } else {
        format!("'{}'", token.replace('\'', "'\\''"))
    }
}

/// Stable opaque marker (old used sha256; any collision-free hash serves the
/// same identity purpose).
fn opaque_marker(value: &str) -> String {
    format!("opaque:{}", blake3::hash(value.as_bytes()).to_hex())
}

/// Canonical argv for a simple command, or `None` when opaque.
pub fn canonical_command_tokens(command: &str) -> Option<Vec<String>> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }
    let tokens = tokenize(trimmed)?;
    if has_shell_meta(trimmed) {
        return None;
    }
    let mut index = 0;
    while index < tokens.len() && is_safe_env_prefix(&tokens[index]) {
        index += 1;
    }
    let remaining = &tokens[index..];
    if remaining.len() >= 3
        && SHELLS.contains(&remaining[0].as_str())
        && (remaining[1] == "-c" || remaining[1] == "-lc")
    {
        return canonical_command_tokens(&remaining[2..].join(" "));
    }
    (!remaining.is_empty()).then(|| remaining.to_vec())
}

/// Canonicalize a command (old `canonicalizeCommand`).
pub fn canonicalize_command(command: &str) -> CanonicalCommand {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return CanonicalCommand {
            canonical: String::new(),
            kind: CanonicalKind::Opaque,
        };
    }
    let Some(tokens) = tokenize(trimmed) else {
        return CanonicalCommand {
            canonical: opaque_marker(trimmed),
            kind: CanonicalKind::Opaque,
        };
    };
    if has_shell_meta(trimmed) {
        return CanonicalCommand {
            canonical: opaque_marker(trimmed),
            kind: CanonicalKind::Opaque,
        };
    }
    let mut index = 0;
    while index < tokens.len() && is_safe_env_prefix(&tokens[index]) {
        index += 1;
    }
    let remaining = &tokens[index..];
    if remaining.len() >= 3
        && SHELLS.contains(&remaining[0].as_str())
        && (remaining[1] == "-c" || remaining[1] == "-lc")
    {
        let inner = canonicalize_command(&remaining[2..].join(" "));
        return CanonicalCommand {
            canonical: inner.canonical,
            kind: CanonicalKind::ShellWrapper,
        };
    }
    CanonicalCommand {
        canonical: remaining
            .iter()
            .map(|t| quote_token(t))
            .collect::<Vec<_>>()
            .join(" "),
        kind: CanonicalKind::Simple,
    }
}

/// Tokens for an exec-policy match: canonical argv or `None` when opaque.
pub fn exec_policy_argv(command: &str) -> Option<Vec<String>> {
    let tokens = canonical_command_tokens(command)?;
    (!tokens.is_empty()).then_some(tokens)
}

/// Split a canonical string back into tokens (old `splitCanonical`).
pub fn split_canonical(canonical: &str) -> Vec<String> {
    canonical
        .split_whitespace()
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

/// Case-folded token text (old `canonicalTokenText`; the NFD/NFC part of the
/// old function only matters for non-ASCII combining marks and is skipped).
pub fn canonical_token_text(value: &str) -> String {
    value.to_lowercase()
}
