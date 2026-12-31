//! Bridge from the validated `[[hooks]]` config section to runtime `HookDef`s.

use omnicode_config::{HookConfig, HooksSection};

use crate::types::{HookDef, HookEvent};

/// Convert a config section into runtime hook definitions.
pub fn defs_from_section(section: &HooksSection) -> Result<Vec<HookDef>, String> {
    section
        .hooks
        .iter()
        .enumerate()
        .map(|(index, hook)| def_from_config(hook, index))
        .collect()
}

/// Convert one validated config entry.
pub fn def_from_config(hook: &HookConfig, index: usize) -> Result<HookDef, String> {
    let event = HookEvent::parse(hook.event.as_str()).ok_or_else(|| {
        format!(
            "hooks[{index}]: unknown event '{}' (expected one of the 20 hook event names)",
            hook.event.as_str()
        )
    })?;
    let def = HookDef {
        event,
        matcher: hook.matcher.clone().filter(|matcher| !matcher.is_empty()),
        command: hook.command.clone(),
        timeout_secs: hook.timeout.unwrap_or(crate::limits::DEFAULT_TIMEOUT_SECS),
        cwd: hook
            .cwd
            .clone()
            .filter(|cwd| !cwd.trim().is_empty())
            .map(std::path::PathBuf::from),
        env: hook.env.clone().into_iter().collect(),
        allow_approve: true,
    };
    def.validate()
        .map_err(|err| format!("hooks[{index}]: {err}"))?;
    Ok(def)
}
