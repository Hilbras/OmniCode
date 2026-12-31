//! Shell-word extraction for command path checks (hard-deny / sensitive scan).
//!
//! The scan is advisory defense-in-depth: it reconstructs shell words with
//! quote/backslash handling and `$HOME`/`${HOME}` expansion so simple quoting
//! tricks (`~/.ss''h/id_rsa`, `"$HOME/.aws/credentials"`) do not hide a path
//! from [`PathPolicy::command_hard_denied`]. It is not a full shell parser —
//! command substitution and other variables stay unresolved; the OS sandbox
//! and the tool-level path guard remain the enforcement boundary.

use std::path::Path;

use crate::path_policy::PathPolicy;

/// Split a shell command into words, honoring single/double quotes, backslash
/// escapes and `$HOME`/`${HOME}` expansion, splitting on unquoted shell
/// metacharacters.
pub(crate) fn shell_words(command: &str, home: &Path) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut chars = command.chars().peekable();
    let home_text = home.to_string_lossy().to_string();
    while let Some(ch) = chars.next() {
        match ch {
            '\'' => {
                in_word = true;
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    current.push(c);
                }
            }
            '"' => {
                in_word = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => {
                            if let Some(next) = chars.next() {
                                match next {
                                    '"' | '\\' | '$' | '`' => current.push(next),
                                    other => {
                                        current.push('\\');
                                        current.push(other);
                                    }
                                }
                            }
                        }
                        '$' => expand_dollar(&mut chars, &mut current, &home_text),
                        other => current.push(other),
                    }
                }
            }
            '\\' => {
                in_word = true;
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            '$' => {
                in_word = true;
                expand_dollar(&mut chars, &mut current, &home_text);
            }
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut current));
                    in_word = false;
                }
            }
            c if matches!(c, ';' | '|' | '&' | '<' | '>' | '(' | ')' | '`') => {
                if in_word {
                    words.push(std::mem::take(&mut current));
                    in_word = false;
                }
                words.push(c.to_string());
            }
            c => {
                in_word = true;
                current.push(c);
            }
        }
    }
    if in_word {
        words.push(current);
    }
    words
}

fn expand_dollar(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    out: &mut String,
    home: &str,
) {
    match chars.peek() {
        Some('{') => {
            chars.next();
            let mut name = String::new();
            let mut closed = false;
            for c in chars.by_ref() {
                if c == '}' {
                    closed = true;
                    break;
                }
                name.push(c);
            }
            if closed && name == "HOME" {
                out.push_str(home);
            } else {
                out.push('$');
                out.push('{');
                out.push_str(&name);
                if closed {
                    out.push('}');
                }
            }
        }
        Some(c) if c.is_ascii_alphanumeric() || *c == '_' => {
            let mut name = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_ascii_alphanumeric() || c == '_' {
                    name.push(c);
                    chars.next();
                } else {
                    break;
                }
            }
            if name == "HOME" {
                out.push_str(home);
            } else {
                out.push('$');
                out.push_str(&name);
            }
        }
        _ => out.push('$'),
    }
}

fn looks_like_path(token: &str) -> bool {
    token.starts_with('~')
        || token.starts_with('/')
        || token.starts_with('.')
        || token.contains('/')
}

fn is_separator(token: &str) -> bool {
    matches!(token, ";" | "|" | "&" | "<" | ">" | "(" | ")" | "`")
}

fn candidate_paths(
    policy: &PathPolicy,
    token: &str,
    cwd: Option<&Path>,
) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Some(cwd) = cwd
        && !token.starts_with('~')
        && !Path::new(token).is_absolute()
    {
        out.push(policy.resolve(&cwd.join(token).to_string_lossy()));
    }
    out.push(policy.resolve(token));
    out
}

/// Expand simple `$var` / `${var}` assignments tracked from earlier words.
fn expand_vars(token: &str, vars: &std::collections::BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut chars = token.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        let mut name = String::new();
        if chars.peek() == Some(&'{') {
            chars.next();
            for n in chars.by_ref() {
                if n == '}' {
                    break;
                }
                name.push(n);
            }
        } else {
            while let Some(&n) = chars.peek() {
                if n.is_ascii_alphanumeric() || n == '_' {
                    name.push(n);
                    chars.next();
                } else {
                    break;
                }
            }
        }
        match vars.get(&name) {
            Some(value) => out.push_str(value),
            None => {
                out.push('$');
                out.push_str(&name);
            }
        }
    }
    out
}

fn track_assignment(token: &str, vars: &mut std::collections::BTreeMap<String, String>) {
    let Some((name, value)) = token.split_once('=') else {
        return;
    };
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return;
    }
    if value.starts_with('~')
        || value.starts_with('/')
        || value.starts_with('.')
        || value.contains('/')
    {
        vars.insert(name.to_string(), value.to_string());
    }
}

fn update_cwd(
    policy: &PathPolicy,
    words: &[String],
    index: usize,
    vars: &std::collections::BTreeMap<String, String>,
) -> (Option<std::path::PathBuf>, usize) {
    match words.get(index + 1) {
        Some(next) if !is_separator(next) && !next.starts_with('-') => {
            let target = expand_vars(next, vars);
            (Some(policy.resolve(&target)), index + 2)
        }
        _ => (Some(policy.home().to_path_buf()), index + 1),
    }
}

/// The first shell word that resolves to a hard-denied path, if any. Tracks
/// simple `cd`/`pushd` and `var=path` assignments so relative paths after a
/// directory change are still evaluated against the effective directory.
pub(crate) fn command_hard_denied(policy: &PathPolicy, command: &str) -> Option<String> {
    let words = shell_words(command, policy.home());
    let mut vars = std::collections::BTreeMap::new();
    let mut cwd: Option<std::path::PathBuf> = None;
    let mut index = 0usize;
    while index < words.len() {
        let token = expand_vars(&words[index], &vars);
        track_assignment(&token, &mut vars);
        if token == "cd" || token == "pushd" {
            let (next_cwd, next_index) = update_cwd(policy, &words, index, &vars);
            cwd = next_cwd;
            index = next_index;
            continue;
        }
        if looks_like_path(&token) {
            for candidate in candidate_paths(policy, &token, cwd.as_deref()) {
                if policy.is_hard_denied(&candidate) {
                    return Some(token);
                }
            }
        }
        index += 1;
    }
    None
}

/// Whether a shell command mentions a sensitive-file path.
pub(crate) fn command_touches_sensitive(policy: &PathPolicy, command: &str) -> bool {
    let words = shell_words(command, policy.home());
    let mut vars = std::collections::BTreeMap::new();
    let mut cwd: Option<std::path::PathBuf> = None;
    let mut index = 0usize;
    while index < words.len() {
        let token = expand_vars(&words[index], &vars);
        track_assignment(&token, &mut vars);
        if token == "cd" || token == "pushd" {
            let (next_cwd, next_index) = update_cwd(policy, &words, index, &vars);
            cwd = next_cwd;
            index = next_index;
            continue;
        }
        if looks_like_path(&token)
            && candidate_paths(policy, &token, cwd.as_deref())
                .iter()
                .any(|candidate| crate::path_policy::is_sensitive_file(candidate))
        {
            return true;
        }
        index += 1;
    }
    false
}
