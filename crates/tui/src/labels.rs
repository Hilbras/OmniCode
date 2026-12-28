//! Display helpers: model id prettifier and permission-mode copy.

use omnicode_config::PermissionMode;

/// Human name for a raw model id: `claude-sonnet-4-5` → `Claude Sonnet 4.5`.
pub fn pretty_model(id: &str) -> String {
    // Join digit-hyphen-digit runs into dotted versions before splitting words.
    let mut joined = String::new();
    let chars: Vec<char> = id.chars().collect();
    for (i, ch) in chars.iter().enumerate() {
        if *ch == '-'
            && i > 0
            && i + 1 < chars.len()
            && chars[i - 1].is_ascii_digit()
            && chars[i + 1].is_ascii_digit()
        {
            joined.push('.');
        } else {
            joined.push(*ch);
        }
    }
    let mut out = String::new();
    for part in joined.split(['-', '_']) {
        if part.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

/// Permission mode display name + description (matches the old TUI copy).
pub fn permission_copy(mode: PermissionMode) -> (&'static str, &'static str) {
    match mode {
        PermissionMode::Manual => (
            "Always Ask",
            "Auto-read only; everything else needs your approval first.",
        ),
        PermissionMode::Auto => (
            "Ask When Needed",
            "Routine edits and commands run automatically; risky actions, questions, and plans still ask.",
        ),
        PermissionMode::Yolo => (
            "Never Ask",
            "Never interrupts you; everything runs and is decided automatically.",
        ),
    }
}
