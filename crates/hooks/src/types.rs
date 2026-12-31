//! Hook event names, payload context, results and decisions (spec 0024a).

use std::path::PathBuf;

use serde_json::{Map, Value, json};

use crate::limits::{
    CLIENT_TYPE, DEFAULT_TIMEOUT_SECS, MAX_ENV_ENTRIES, MAX_TIMEOUT_SECS, MIN_TIMEOUT_SECS,
};

/// The 20 external hook events (exact wire names).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum HookEvent {
    UserPromptSubmit,
    UserPromptQueued,
    PreToolUse,
    PostToolUse,
    PostToolUseFailure,
    Stop,
    StopFailure,
    Interrupt,
    TurnStarted,
    PermissionRequest,
    PermissionResult,
    SessionStart,
    SessionEnd,
    SessionHeartbeat,
    SubagentStart,
    SubagentStop,
    TaskStarted,
    Notification,
    PreCompact,
    PostCompact,
}

impl HookEvent {
    /// All events in canonical order.
    pub const ALL: [HookEvent; 20] = [
        HookEvent::UserPromptSubmit,
        HookEvent::UserPromptQueued,
        HookEvent::PreToolUse,
        HookEvent::PostToolUse,
        HookEvent::PostToolUseFailure,
        HookEvent::Stop,
        HookEvent::StopFailure,
        HookEvent::Interrupt,
        HookEvent::TurnStarted,
        HookEvent::PermissionRequest,
        HookEvent::PermissionResult,
        HookEvent::SessionStart,
        HookEvent::SessionEnd,
        HookEvent::SessionHeartbeat,
        HookEvent::SubagentStart,
        HookEvent::SubagentStop,
        HookEvent::TaskStarted,
        HookEvent::Notification,
        HookEvent::PreCompact,
        HookEvent::PostCompact,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            HookEvent::UserPromptSubmit => "UserPromptSubmit",
            HookEvent::UserPromptQueued => "UserPromptQueued",
            HookEvent::PreToolUse => "PreToolUse",
            HookEvent::PostToolUse => "PostToolUse",
            HookEvent::PostToolUseFailure => "PostToolUseFailure",
            HookEvent::Stop => "Stop",
            HookEvent::StopFailure => "StopFailure",
            HookEvent::Interrupt => "Interrupt",
            HookEvent::TurnStarted => "TurnStarted",
            HookEvent::PermissionRequest => "PermissionRequest",
            HookEvent::PermissionResult => "PermissionResult",
            HookEvent::SessionStart => "SessionStart",
            HookEvent::SessionEnd => "SessionEnd",
            HookEvent::SessionHeartbeat => "SessionHeartbeat",
            HookEvent::SubagentStart => "SubagentStart",
            HookEvent::SubagentStop => "SubagentStop",
            HookEvent::TaskStarted => "TaskStarted",
            HookEvent::Notification => "Notification",
            HookEvent::PreCompact => "PreCompact",
            HookEvent::PostCompact => "PostCompact",
        }
    }

    /// Parse an exact event name (case-sensitive).
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.as_str() == name)
    }
}

impl std::fmt::Display for HookEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Runtime hook rule (validated config entry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookDef {
    pub event: HookEvent,
    pub matcher: Option<String>,
    pub command: String,
    pub timeout_secs: u64,
    pub cwd: Option<PathBuf>,
    pub env: std::collections::BTreeMap<String, String>,
    /// Whether this hook may return `approve` (auto-grant an Ask-level tool
    /// call). Plugin-contributed hooks cannot auto-approve.
    pub allow_approve: bool,
}

impl HookDef {
    pub fn new(event: HookEvent, command: impl Into<String>) -> Self {
        Self {
            event,
            matcher: None,
            command: command.into(),
            timeout_secs: DEFAULT_TIMEOUT_SECS,
            cwd: None,
            env: std::collections::BTreeMap::new(),
            allow_approve: true,
        }
    }

    pub fn with_matcher(mut self, matcher: impl Into<String>) -> Self {
        self.matcher = Some(matcher.into());
        self
    }

    pub fn with_timeout(mut self, secs: u64) -> Self {
        self.timeout_secs = secs;
        self
    }

    pub fn with_cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    /// Validate limits/names for a runtime rule (config is also validated at
    /// parse time; this protects programmatic callers).
    pub fn validate(&self) -> Result<(), String> {
        if self.command.trim().is_empty() {
            return Err("hook command must not be empty".into());
        }
        if !(MIN_TIMEOUT_SECS..=MAX_TIMEOUT_SECS).contains(&self.timeout_secs) {
            return Err(format!(
                "hook timeout must be between {MIN_TIMEOUT_SECS} and {MAX_TIMEOUT_SECS} seconds"
            ));
        }
        if self.env.len() > MAX_ENV_ENTRIES {
            return Err(format!(
                "at most {MAX_ENV_ENTRIES} environment variables per hook"
            ));
        }
        for key in self.env.keys() {
            if !valid_env_key(key) {
                return Err(format!(
                    "environment variable names must match [A-Za-z_][A-Za-z0-9_]* (got '{key}')"
                ));
            }
        }
        Ok(())
    }
}

pub fn valid_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Session facts attached to every hook payload base.
#[derive(Debug, Clone)]
pub struct HookContext {
    pub session_id: String,
    pub session_title: String,
    pub cwd: PathBuf,
    pub client_type: String,
}

impl HookContext {
    pub fn new(
        session_id: impl Into<String>,
        session_title: impl Into<String>,
        cwd: impl Into<PathBuf>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            session_title: session_title.into(),
            cwd: cwd.into(),
            client_type: CLIENT_TYPE.to_string(),
        }
    }

    /// Build the stdin payload: base keys plus event-specific snake_case
    /// fields from `extra`.
    pub fn payload(&self, event: HookEvent, extra: &Value) -> Value {
        let mut map = Map::new();
        map.insert("hook_event_name".into(), json!(event.as_str()));
        map.insert("session_id".into(), json!(self.session_id));
        map.insert("session_title".into(), json!(self.session_title));
        map.insert("client_type".into(), json!(self.client_type));
        map.insert("cwd".into(), json!(self.cwd.display().to_string()));
        if let Some(extra) = extra.as_object() {
            for (key, value) in extra {
                map.insert(key.clone(), value.clone());
            }
        }
        Value::Object(map)
    }
}

/// What one hook process decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HookAction {
    #[default]
    Allow,
    Block,
    Approve,
}

/// Outcome of running one hook process.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HookResult {
    pub action: HookAction,
    pub message: Option<String>,
    pub reason: Option<String>,
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub errored: bool,
    pub structured_output: bool,
}

impl HookResult {
    /// Fail-open allow result with an error note.
    pub fn errored(message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            action: HookAction::Allow,
            message: Some(message.clone()),
            reason: Some(message),
            errored: true,
            ..Default::default()
        }
    }
}

/// Resolved decision across all matching hooks for one event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookDecision {
    Block { reason: String },
    Approve { reason: Option<String> },
}

impl HookDecision {
    pub fn kind(&self) -> &'static str {
        match self {
            HookDecision::Block { .. } => "block",
            HookDecision::Approve { .. } => "approve",
        }
    }

    pub fn reason(&self) -> Option<&str> {
        match self {
            HookDecision::Block { reason } => Some(reason),
            HookDecision::Approve { reason } => reason.as_deref(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_names_are_unique_and_roundtrip() {
        let mut names: Vec<&str> = HookEvent::ALL.iter().map(|e| e.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 20);
        for event in HookEvent::ALL {
            assert_eq!(HookEvent::parse(event.as_str()), Some(event));
        }
        assert_eq!(HookEvent::parse("preToolUse"), None);
    }

    #[test]
    fn env_key_validation_and_limits() {
        assert!(valid_env_key("A"));
        assert!(valid_env_key("_X9"));
        assert!(!valid_env_key("1A"));
        assert!(!valid_env_key("BAD-NAME"));
        let mut def = HookDef::new(HookEvent::PreToolUse, "echo ok");
        def.timeout_secs = 0;
        assert!(def.validate().is_err());
        def.timeout_secs = 601;
        assert!(def.validate().is_err());
        def.timeout_secs = 30;
        def.matcher = Some("Bash|Write".into());
        assert!(def.validate().is_ok());
    }

    #[test]
    fn payload_base_and_extra_fields() {
        let ctx = HookContext::new("s-1", "My Session", "/work");
        let payload = ctx.payload(HookEvent::PreToolUse, &json!({"tool_name": "Bash"}));
        assert_eq!(payload["hook_event_name"], "PreToolUse");
        assert_eq!(payload["session_id"], "s-1");
        assert_eq!(payload["session_title"], "My Session");
        assert_eq!(payload["client_type"], CLIENT_TYPE);
        assert_eq!(payload["cwd"], "/work");
        assert_eq!(payload["tool_name"], "Bash");
    }
}
