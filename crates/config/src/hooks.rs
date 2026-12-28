//! `[[hooks]]` external hook rules (spec 0024a): exactly six fields per rule
//! (`event`, `matcher`, `command`, `timeout`, `cwd`, `env`); unknown fields,
//! unknown events, out-of-range timeouts and bad env keys fail config load.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};

pub const DEFAULT_HOOK_TIMEOUT_SECS: u64 = 30;
pub const MIN_HOOK_TIMEOUT_SECS: u64 = 1;
pub const MAX_HOOK_TIMEOUT_SECS: u64 = 600;
pub const MAX_HOOK_ENV_ENTRIES: usize = 64;

/// The 20 known hook event names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, JsonSchema)]
pub enum HookEventName {
    #[serde(rename = "UserPromptSubmit")]
    UserPromptSubmit,
    #[serde(rename = "UserPromptQueued")]
    UserPromptQueued,
    #[serde(rename = "PreToolUse")]
    PreToolUse,
    #[serde(rename = "PostToolUse")]
    PostToolUse,
    #[serde(rename = "PostToolUseFailure")]
    PostToolUseFailure,
    #[serde(rename = "Stop")]
    Stop,
    #[serde(rename = "StopFailure")]
    StopFailure,
    #[serde(rename = "Interrupt")]
    Interrupt,
    #[serde(rename = "TurnStarted")]
    TurnStarted,
    #[serde(rename = "PermissionRequest")]
    PermissionRequest,
    #[serde(rename = "PermissionResult")]
    PermissionResult,
    #[serde(rename = "SessionStart")]
    SessionStart,
    #[serde(rename = "SessionEnd")]
    SessionEnd,
    #[serde(rename = "SessionHeartbeat")]
    SessionHeartbeat,
    #[serde(rename = "SubagentStart")]
    SubagentStart,
    #[serde(rename = "SubagentStop")]
    SubagentStop,
    #[serde(rename = "TaskStarted")]
    TaskStarted,
    #[serde(rename = "Notification")]
    Notification,
    #[serde(rename = "PreCompact")]
    PreCompact,
    #[serde(rename = "PostCompact")]
    PostCompact,
}

impl HookEventName {
    pub const ALL: [HookEventName; 20] = [
        HookEventName::UserPromptSubmit,
        HookEventName::UserPromptQueued,
        HookEventName::PreToolUse,
        HookEventName::PostToolUse,
        HookEventName::PostToolUseFailure,
        HookEventName::Stop,
        HookEventName::StopFailure,
        HookEventName::Interrupt,
        HookEventName::TurnStarted,
        HookEventName::PermissionRequest,
        HookEventName::PermissionResult,
        HookEventName::SessionStart,
        HookEventName::SessionEnd,
        HookEventName::SessionHeartbeat,
        HookEventName::SubagentStart,
        HookEventName::SubagentStop,
        HookEventName::TaskStarted,
        HookEventName::Notification,
        HookEventName::PreCompact,
        HookEventName::PostCompact,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            HookEventName::UserPromptSubmit => "UserPromptSubmit",
            HookEventName::UserPromptQueued => "UserPromptQueued",
            HookEventName::PreToolUse => "PreToolUse",
            HookEventName::PostToolUse => "PostToolUse",
            HookEventName::PostToolUseFailure => "PostToolUseFailure",
            HookEventName::Stop => "Stop",
            HookEventName::StopFailure => "StopFailure",
            HookEventName::Interrupt => "Interrupt",
            HookEventName::TurnStarted => "TurnStarted",
            HookEventName::PermissionRequest => "PermissionRequest",
            HookEventName::PermissionResult => "PermissionResult",
            HookEventName::SessionStart => "SessionStart",
            HookEventName::SessionEnd => "SessionEnd",
            HookEventName::SessionHeartbeat => "SessionHeartbeat",
            HookEventName::SubagentStart => "SubagentStart",
            HookEventName::SubagentStop => "SubagentStop",
            HookEventName::TaskStarted => "TaskStarted",
            HookEventName::Notification => "Notification",
            HookEventName::PreCompact => "PreCompact",
            HookEventName::PostCompact => "PostCompact",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.as_str() == name)
    }
}

impl<'de> Deserialize<'de> for HookEventName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        HookEventName::parse(raw.trim()).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "unknown hook event '{raw}'; expected one of the 20 hook event names"
            ))
        })
    }
}

/// One validated hook rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct HookConfig {
    pub event: HookEventName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHookConfig {
    event: HookEventName,
    #[serde(default)]
    matcher: Option<String>,
    command: String,
    #[serde(default)]
    timeout: Option<u64>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
}

impl<'de> Deserialize<'de> for HookConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawHookConfig::deserialize(deserializer)?;
        if raw.command.trim().is_empty() {
            return Err(serde::de::Error::custom("hook command must not be empty"));
        }
        if let Some(timeout) = raw.timeout
            && !(MIN_HOOK_TIMEOUT_SECS..=MAX_HOOK_TIMEOUT_SECS).contains(&timeout)
        {
            return Err(serde::de::Error::custom(format!(
                "hook timeout must be between {MIN_HOOK_TIMEOUT_SECS} and {MAX_HOOK_TIMEOUT_SECS} seconds"
            )));
        }
        if raw.env.len() > MAX_HOOK_ENV_ENTRIES {
            return Err(serde::de::Error::custom(format!(
                "at most {MAX_HOOK_ENV_ENTRIES} environment variables per hook"
            )));
        }
        for key in raw.env.keys() {
            if !valid_hook_env_key(key) {
                return Err(serde::de::Error::custom(format!(
                    "environment variable names must match [A-Za-z_][A-Za-z0-9_]* (got '{key}')"
                )));
            }
        }
        Ok(HookConfig {
            event: raw.event,
            matcher: raw.matcher,
            command: raw.command,
            timeout: raw.timeout,
            cwd: raw.cwd,
            env: raw.env,
        })
    }
}

pub fn valid_hook_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `[[hooks]]` section: a list of hook rules.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct HooksSection {
    pub hooks: Vec<HookConfig>,
}

impl HooksSection {
    pub fn is_empty(&self) -> bool {
        self.hooks.is_empty()
    }

    pub fn len(&self) -> usize {
        self.hooks.len()
    }

    /// Incremental layer merge: a non-empty list replaces the layer below
    /// (project/global layers do not concatenate hook rules).
    pub fn merge_from(&mut self, other: &HooksSection) {
        if !other.hooks.is_empty() {
            *self = other.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_array_of_tables_and_rejects_bad_rules() {
        let cfg: crate::Config = crate::parse_toml(
            "[[hooks]]\nevent = \"PreToolUse\"\nmatcher = \"Bash\"\ncommand = \"echo ok\"\ntimeout = 5\nenv = { OMNI = \"1\" }\n",
        )
        .unwrap();
        assert_eq!(cfg.hooks.len(), 1);
        assert_eq!(cfg.hooks.hooks[0].event, HookEventName::PreToolUse);
        assert_eq!(cfg.hooks.hooks[0].timeout, Some(5));

        assert!(crate::parse_toml("[[hooks]]\nevent = \"Nope\"\ncommand = \"x\"\n").is_err());
        assert!(
            crate::parse_toml("[[hooks]]\nevent = \"Stop\"\ncommand = \"x\"\nnoop = 1\n").is_err()
        );
        assert!(
            crate::parse_toml("[[hooks]]\nevent = \"Stop\"\ncommand = \"x\"\ntimeout = 0\n")
                .is_err()
        );
        assert!(
            crate::parse_toml("[[hooks]]\nevent = \"Stop\"\ncommand = \"x\"\ntimeout = 601\n")
                .is_err()
        );
        assert!(
            crate::parse_toml(
                "[[hooks]]\nevent = \"Stop\"\ncommand = \"x\"\nenv = { \"BAD-KEY\" = \"1\" }\n"
            )
            .is_err()
        );
        assert!(crate::parse_toml("[[hooks]]\nevent = \"Stop\"\ncommand = \"  \"\n").is_err());
    }
}
