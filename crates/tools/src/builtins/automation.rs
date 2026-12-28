//! Automation tools: `AutomationCreate`, `AutomationList`, `AutomationPause`,
//! `AutomationResume`, `AutomationDelete` (spec 0020d).

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::ports::{AutomationCreateView, AutomationPort, AutomationView};
use crate::registry::Registry;

const CREATE_DESCRIPTION: &str = "Create an automation that runs a prompt, a fixed shell command or a confined code action once at a set time (at), on an interval (every), on a cron schedule, or when a matching event arrives. Mutating automation tools require approval and are blocked in plan mode.";
const LIST_DESCRIPTION: &str = "List automations with their trigger, action, status, next due time, run count and last outcome. Read-only and safe in plan mode.";
pub(super) fn port(ctx: &ToolContext) -> Result<Arc<dyn AutomationPort>, String> {
    ctx.automation_port
        .clone()
        .ok_or_else(|| "automation port unavailable".to_string())
}

pub(super) fn valid_id(id: &str) -> bool {
    id.starts_with("aut_")
        && id.len() > 4
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub(super) fn view_json(view: &AutomationView) -> Value {
    json!({
        "id": view.id,
        "name": view.name,
        "status": view.status,
        "trigger": view.trigger,
        "action": view.action,
        "nextDueAt": view.next_due_at,
        "runCount": view.run_count,
        "lastOutcome": view.last_outcome,
        "lastOutput": view.last_output,
        "authorSessionId": view.author_session_id,
    })
}

fn render_view(view: &AutomationView) -> String {
    let mut lines = vec![
        format!("id: {}", view.id),
        format!("name: {}", view.name),
        format!("trigger: {}", view.trigger),
        format!("action: {}", view.action),
        format!("status: {}", view.status),
        format!(
            "nextDueAt: {}",
            view.next_due_at.as_deref().unwrap_or("null")
        ),
    ];
    if let Some(outcome) = &view.last_outcome {
        lines.push(format!("lastOutcome: {outcome}"));
    }
    lines.join("\n")
}

fn export_view(view: &AutomationView) -> String {
    let mut records = vec![
        format!("id: {}", view.id),
        format!("name: {}", view.name),
        format!("trigger: {}", view.trigger),
        format!("action: {}", view.action),
        format!("status: {}", view.status),
        format!(
            "nextDueAt: {}",
            view.next_due_at.as_deref().unwrap_or("null")
        ),
        format!("runCount: {}", view.run_count),
    ];
    if let Some(outcome) = &view.last_outcome {
        records.push(format!("lastOutcome: {outcome}"));
    }
    if let Some(output) = &view.last_output {
        let one_line = output.split_whitespace().collect::<Vec<_>>().join(" ");
        let preview: String = if one_line.len() > 200 {
            let mut end = 200;
            while end > 0 && !one_line.is_char_boundary(end) {
                end -= 1;
            }
            format!("{}…", &one_line[..end])
        } else {
            one_line
        };
        records.push(format!("lastOutput: {preview:?}"));
    }
    records.join("\n")
}

fn validate_keys(
    obj: &serde_json::Map<String, Value>,
    allowed: &[&str],
    what: &str,
) -> Result<(), String> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown {what} field '{key}'"));
        }
    }
    Ok(())
}

fn validate_trigger(trigger: &Value) -> Result<(), String> {
    let obj = trigger
        .as_object()
        .ok_or_else(|| "trigger must be an object".to_string())?;
    let ty = obj
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "trigger.type is required".to_string())?;
    let required_nonempty = |field: &str| -> Result<(), String> {
        obj.get(field)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|_| ())
            .ok_or_else(|| format!("trigger.{field} must be a non-empty string"))
    };
    let check_tz = || -> Result<(), String> {
        if let Some(tz) = obj.get("tz")
            && !tz.is_string()
        {
            return Err("trigger.tz must be a string".into());
        }
        Ok(())
    };
    match ty {
        "at" => {
            validate_keys(obj, &["type", "at", "tz"], "trigger")?;
            required_nonempty("at")?;
            check_tz()
        }
        "every" => {
            validate_keys(obj, &["type", "every", "tz"], "trigger")?;
            required_nonempty("every")?;
            check_tz()
        }
        "cron" => {
            validate_keys(obj, &["type", "cron", "tz"], "trigger")?;
            required_nonempty("cron")?;
            check_tz()
        }
        "event" => {
            validate_keys(obj, &["type", "server", "event", "args"], "trigger")?;
            required_nonempty("server")?;
            required_nonempty("event")?;
            Ok(())
        }
        _ => Err("trigger.type must be at | every | cron | event".into()),
    }
}

fn validate_action(action: &Value) -> Result<(), String> {
    let obj = action
        .as_object()
        .ok_or_else(|| "action must be an object".to_string())?;
    let ty = obj
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "action.type is required".to_string())?;
    let required_nonempty = |field: &str| -> Result<(), String> {
        obj.get(field)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|_| ())
            .ok_or_else(|| format!("action.{field} must be a non-empty string"))
    };
    match ty {
        "prompt" => {
            validate_keys(obj, &["type", "prompt", "to"], "action")?;
            required_nonempty("prompt")?;
            if let Some(to) = obj.get("to") {
                let to = to
                    .as_object()
                    .ok_or_else(|| "action.to must be an object".to_string())?;
                validate_keys(to, &["session", "subagent", "model"], "action.to")?;
                for key in ["session", "subagent", "model"] {
                    if let Some(v) = to.get(key)
                        && !v.is_string()
                    {
                        return Err(format!("action.to.{key} must be a string"));
                    }
                }
            }
            Ok(())
        }
        "shell" => {
            validate_keys(obj, &["type", "command"], "action")?;
            required_nonempty("command")
        }
        "code" => {
            validate_keys(obj, &["type", "code", "args"], "action")?;
            required_nonempty("code")
        }
        _ => Err("action.type must be prompt | shell | code".into()),
    }
}

pub struct AutomationCreateTool {
    meta: ToolMeta,
}

impl AutomationCreateTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "AutomationCreate",
            CREATE_DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "name": {"type": "string", "description": "Short label shown in lists."},
                    "trigger": {
                        "type": "object",
                        "description": "Trigger: {type:'at', at, tz?} | {type:'every', every, tz?} | {type:'cron', cron, tz?} | {type:'event', server, event, args?}."
                    },
                    "action": {
                        "type": "object",
                        "description": "Action: {type:'prompt', prompt, to?:{session?|subagent?, model?}} | {type:'shell', command} | {type:'code', code, args?}."
                    },
                    "expires": {"type": "string", "description": "Optional stop time: instant, wall-clock, or 'in 8 hours'."},
                    "timeout": {"type": "string", "description": "Optional max run duration for shell/code actions, e.g. '10 minutes'."},
                    "state": {"description": "Initial JSON state for the automation."},
                    "directory": {"type": "string", "description": "Optional working directory for shell/run actions."}
                },
                "required": ["name", "trigger", "action"]
            }),
        );
        meta.aliases = vec!["automation_create".into()];
        meta.read_only = false;
        meta.concurrent_safe = false;
        meta.side_effect = SideEffect::External;
        Self { meta }
    }
}

impl Default for AutomationCreateTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for AutomationCreateTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn validate(&self, args: &Value) -> Vec<String> {
        let mut issues = crate::schema::validate_against(&self.meta.parameters, args);
        if let Some(name) = args.get("name").and_then(|v| v.as_str())
            && name.trim().is_empty()
        {
            issues.push("field 'name' must not be empty".into());
        }
        if let Some(trigger) = args.get("trigger")
            && let Err(message) = validate_trigger(trigger)
        {
            issues.push(message);
        }
        if let Some(action) = args.get("action")
            && let Err(message) = validate_action(action)
        {
            issues.push(message);
        }
        issues
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let issues = self.validate(&args);
        if !issues.is_empty() {
            return ToolResult::err(format!("invalid arguments: {}", issues.join("; ")));
        }
        let Some(name) = args.get("name").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'name'");
        };
        let Some(trigger) = args.get("trigger").cloned() else {
            return ToolResult::err("missing 'trigger'");
        };
        let Some(action) = args.get("action").cloned() else {
            return ToolResult::err("missing 'action'");
        };
        let port = match port(ctx) {
            Ok(port) => port,
            Err(message) => return ToolResult::err(message),
        };
        let request = AutomationCreateView {
            name: name.to_string(),
            trigger,
            action,
            expires: args
                .get("expires")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            timeout: args
                .get("timeout")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            state: args.get("state").cloned(),
            directory: args
                .get("directory")
                .and_then(|v| v.as_str())
                .map(str::to_string),
        };
        match port.create(request) {
            Ok(view) => ToolResult::ok(render_view(&view))
                .with_output(view_json(&view))
                .with_metadata(json!({"automation_id": view.id, "status": view.status})),
            Err(message) => ToolResult::err(message),
        }
    }
}

pub struct AutomationListTool {
    meta: ToolMeta,
}

impl AutomationListTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "AutomationList",
            LIST_DESCRIPTION,
            json!({"type": "object", "additionalProperties": false, "properties": {}}),
        );
        meta.aliases = vec!["automation_list".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.side_effect = SideEffect::None;
        Self { meta }
    }
}

impl Default for AutomationListTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for AutomationListTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, _args: Value, ctx: &ToolContext) -> ToolResult {
        let port = match port(ctx) {
            Ok(port) => port,
            Err(message) => return ToolResult::err(message),
        };
        match port.list() {
            Ok(views) => {
                let header = format!("automations: {}", views.len());
                let text = if views.is_empty() {
                    format!("{header}\nNo automations.")
                } else {
                    let records: Vec<String> = views.iter().map(export_view).collect();
                    format!("{header}\n{}", records.join("\n---\n"))
                };
                let output: Vec<Value> = views.iter().map(view_json).collect();
                ToolResult::ok(text)
                    .with_output(json!({"automations": output}))
                    .with_metadata(json!({"automations": views.len()}))
            }
            Err(message) => ToolResult::err(message),
        }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(Arc::new(AutomationCreateTool::new()));
    registry.register(Arc::new(AutomationListTool::new()));
}
