//! Automation entities (`aut_*`): triggers (`at`/`every`/`cron`/`event`),
//! actions (`prompt`/`shell`/`code`), deterministic run sessions and schedule
//! math shared by the durable service and host tools (spec 0020d).

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use crate::automation_parse::{
    bound_output, event_prompt_text, resolve_at, trigger_first_due, trigger_next_due,
    trigger_timezone, validate_action,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AutomationTrigger {
    /// One-shot instant/wall-clock/relative ("in 10 minutes").
    At {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tz: Option<String>,
    },
    /// Fixed interval (`every: "1 hour"`).
    Every {
        every: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tz: Option<String>,
    },
    /// 5-field cron in the pinned/default timezone.
    Cron {
        cron: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tz: Option<String>,
    },
    /// Event watch: matched server + event + args subset.
    Event {
        server: String,
        event: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Value>,
    },
}

impl AutomationTrigger {
    pub fn tz(&self) -> Option<&str> {
        match self {
            AutomationTrigger::At { tz, .. }
            | AutomationTrigger::Every { tz, .. }
            | AutomationTrigger::Cron { tz, .. } => tz.as_deref(),
            AutomationTrigger::Event { .. } => None,
        }
    }

    pub fn summary(&self) -> String {
        match self {
            AutomationTrigger::At { at, .. } => format!("at {at}"),
            AutomationTrigger::Every { every, .. } => format!("every {every}"),
            AutomationTrigger::Cron { cron, .. } => format!("cron {cron}"),
            AutomationTrigger::Event { server, event, .. } => {
                format!("event {server}/{event}")
            }
        }
    }

    pub fn matches_event(&self, server: &str, event: &str, args: Option<&Value>) -> bool {
        let AutomationTrigger::Event {
            server: s,
            event: e,
            args: expected,
        } = self
        else {
            return false;
        };
        if s != server || e != event {
            return false;
        }
        match expected {
            None => true,
            Some(expected) => match (expected, args) {
                (Value::Object(want), Some(Value::Object(got))) => want
                    .iter()
                    .all(|(key, value)| got.get(key).is_some_and(|v| v == value)),
                (want, Some(got)) => want == got,
                (_, None) => false,
            },
        }
    }
}

/// Where a prompt action goes: an existing session, or a deterministic run
/// session for a subagent/model (absent = the author session).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PromptTarget {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subagent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AutomationAction {
    Prompt {
        prompt: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<PromptTarget>,
    },
    Shell {
        command: String,
    },
    Code {
        code: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Value>,
    },
}

impl AutomationAction {
    pub fn summary(&self) -> String {
        match self {
            AutomationAction::Prompt { prompt, to } => {
                let mut desc = format!("prompt: {}", preview(prompt, 80));
                if let Some(to) = to {
                    if let Some(sub) = &to.subagent {
                        desc.push_str(&format!(" -> {sub}"));
                        if let Some(model) = &to.model {
                            desc.push_str(&format!(" ({model})"));
                        }
                    } else if let Some(session) = &to.session {
                        desc.push_str(&format!(" -> {session}"));
                    }
                }
                desc
            }
            AutomationAction::Shell { command } => format!("shell: {}", preview(command, 80)),
            AutomationAction::Code { .. } => "code (unavailable)".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationStatus {
    Active,
    Paused,
    Done,
}

impl AutomationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            AutomationStatus::Active => "active",
            AutomationStatus::Paused => "paused",
            AutomationStatus::Done => "done",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationOutcome {
    Fired,
    Late,
    Skipped,
    Disabled,
    Failed,
    Expired,
}

impl AutomationOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            AutomationOutcome::Fired => "fired",
            AutomationOutcome::Late => "late",
            AutomationOutcome::Skipped => "skipped",
            AutomationOutcome::Disabled => "disabled",
            AutomationOutcome::Failed => "failed",
            AutomationOutcome::Expired => "expired",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Automation {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    pub trigger: AutomationTrigger,
    pub action: AutomationAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
    pub status: AutomationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_due_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<i64>,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub run_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_outcome: Option<AutomationOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_output: Option<String>,
    #[serde(default)]
    pub state: Value,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomationCreateRequest {
    pub name: String,
    pub trigger: AutomationTrigger,
    pub action: AutomationAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<String>,
    #[serde(default)]
    pub state: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_agent: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuthorContext {
    pub session_id: Option<String>,
    pub agent: Option<String>,
}

impl Automation {
    pub fn author_matches(&self, viewer: Option<&AuthorContext>) -> bool {
        let Some(viewer) = viewer else {
            return true;
        };
        if let Some(author) = &self.author_session_id
            && viewer.session_id.as_deref() != Some(author.as_str())
        {
            return false;
        }
        if let Some(author) = &self.author_agent
            && viewer.agent.as_deref() != Some(author.as_str())
        {
            return false;
        }
        true
    }

    pub fn trigger_summary(&self) -> String {
        self.trigger.summary()
    }

    pub fn action_summary(&self) -> String {
        self.action.summary()
    }

    pub fn is_prompt(&self) -> bool {
        matches!(self.action, AutomationAction::Prompt { .. })
    }
}

/// Deterministic child session id for a prompt action run: `ses_<aut>_<run>`.
pub fn run_session_id(automation_id: &str, run_number: u32) -> String {
    format!("ses_{automation_id}_{run_number}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct AutomationPromptRequest {
    pub automation_id: String,
    pub name: String,
    pub run: u32,
    pub prompt: String,
    /// Existing author/explicit session target.
    pub session_id: Option<String>,
    /// Subagent id for deterministic run-session prompt actions.
    pub subagent: Option<String>,
    pub model: Option<String>,
    /// `Some(ses_<aut>_<run>)` when the target is a deterministic run session.
    pub run_session_id: Option<String>,
    pub directory: Option<String>,
    pub event: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutomationPromptResult {
    pub session_id: String,
    pub output: String,
}

/// Host seam used by the durable automation service to run prompt actions.
pub trait AutomationHost: Send + Sync {
    fn prompt(&self, _request: &AutomationPromptRequest) -> Result<AutomationPromptResult, String> {
        Err("prompt action host unavailable".into())
    }
}

fn preview(text: &str, max_bytes: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.len() <= max_bytes {
        return single;
    }
    let mut end = max_bytes;
    while end > 0 && !single.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &single[..end])
}
