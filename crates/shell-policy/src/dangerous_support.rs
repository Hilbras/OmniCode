//! Helpers for the dangerous-command guard: command-name normalization,
//! option skipping, wrapper operand handling, and literal operand extraction
//! (old `dangerous-command-ask.ts` tail).

use crate::parse::ParsedNode;

pub(crate) const UNSAFE_OPERAND: &[char] = &['$', '`', '*', '?', '[', ']', '~'];
pub(crate) const RM_SAFE_TEMP_ROOTS: &[&str] = &["/tmp", "/temp"];
pub(crate) const WRAPPER_VALUE_OPTIONS: &[&str] = &[
    "-u",
    "--unset",
    "-C",
    "--chdir",
    "-S",
    "--split-string",
    "-a",
    "-n",
    "--adjustment",
];

pub(crate) fn contains_unsafe_operand(text: &str) -> bool {
    text.chars().any(|c| UNSAFE_OPERAND.contains(&c))
}

pub(crate) fn is_safe_temp_rm_operand(operand: &str) -> bool {
    if operand.split('/').any(|seg| seg == "..") {
        return false;
    }
    RM_SAFE_TEMP_ROOTS
        .iter()
        .any(|root| operand == *root || operand.starts_with(&format!("{root}/")))
}

pub(crate) fn normalize_command_name(raw: &str) -> String {
    let mut name = raw;
    if let Some(index) = name.rfind(['/', '\\']) {
        name = &name[index + 1..];
    }
    let mut name = name.to_lowercase();
    if let Some(stripped) = name.strip_suffix(".exe") {
        name = stripped.to_string();
    }
    name
}

pub(crate) fn drop_leading_options<'a>(args: &'a [String], value_options: &[&str]) -> &'a [String] {
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--" {
            return &args[i + 1..];
        }
        if arg == "-" || !arg.starts_with('-') {
            return &args[i..];
        }
        if !arg.contains('=') && value_options.contains(&arg.as_str()) {
            i += 1;
        }
        i += 1;
    }
    &[]
}

pub(crate) fn drop_launch_wrapper_operands<'a>(name: &str, args: &'a [String]) -> &'a [String] {
    let mut rest = drop_leading_options(args, WRAPPER_VALUE_OPTIONS);
    if name == "env" {
        let mut i = if rest.first().map(String::as_str) == Some("-") {
            1
        } else {
            0
        };
        while i < rest.len() && is_env_assignment(&rest[i]) {
            i += 1;
        }
        rest = &rest[i..];
    }
    rest
}

pub(crate) fn is_env_assignment(arg: &str) -> bool {
    let Some((name, _)) = arg.split_once('=') else {
        return false;
    };
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub(crate) fn literal_text(node: &ParsedNode) -> Option<String> {
    match node.kind.as_str() {
        "word" => {
            let raw = &node.text;
            if contains_unsafe_operand(raw) {
                return None;
            }
            let unescaped = unescape(raw);
            if contains_unsafe_operand(&unescaped) {
                return None;
            }
            Some(unescaped)
        }
        "number" => Some(node.text.clone()),
        "raw_string" => {
            if node.text.len() < 2 {
                return None;
            }
            let value = &node.text[1..node.text.len() - 1];
            if contains_unsafe_operand(value) {
                return None;
            }
            Some(value.to_string())
        }
        "string" => {
            let mut value = String::new();
            for child in &node.children {
                if child.kind == "string_content" {
                    value.push_str(&child.text);
                } else if child.named {
                    return None;
                }
            }
            if contains_unsafe_operand(&value) {
                return None;
            }
            Some(value)
        }
        _ => None,
    }
}

/// Unescape backslash pairs (`\x` → `x`) the way the old `replaceAll(/\\(.)/gs, '$1')` does.
pub(crate) fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
}
