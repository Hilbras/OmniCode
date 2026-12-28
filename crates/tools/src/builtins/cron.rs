//! Cron tools: `CronCreate`, `CronList`, `CronDelete` (spec 0020d).

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::limits::{CRON_ID_LEN, CRON_MAX_PROMPT_BYTES, CRON_PROMPT_PREVIEW_BYTES};
use crate::ports::{CronCreateRequest, CronJobView, CronPort};
use crate::registry::Registry;

use super::cron_copy::{CRON_CREATE_DESCRIPTION, CRON_DELETE_DESCRIPTION, CRON_LIST_DESCRIPTION};

const MS_PER_DAY: f64 = 86_400_000.0;

fn port(ctx: &ToolContext) -> Result<Arc<dyn CronPort>, String> {
    ctx.cron_port
        .clone()
        .ok_or_else(|| "cron port unavailable".to_string())
}

fn preview_prompt(prompt: &str) -> String {
    if prompt.len() <= CRON_PROMPT_PREVIEW_BYTES {
        return prompt.to_string();
    }
    let mut end = CRON_PROMPT_PREVIEW_BYTES;
    while end > 0 && !prompt.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…(truncated)", &prompt[..end])
}

fn age_days(now_ms: i64, created_at: i64) -> f64 {
    (now_ms.saturating_sub(created_at)) as f64 / MS_PER_DAY
}

fn create_json(job: &CronJobView) -> Value {
    json!({
        "id": job.id,
        "cron": job.cron,
        "humanSchedule": job.human_schedule,
        "recurring": job.recurring,
        "nextFireAt": job.next_fire_at,
    })
}

pub fn format_create_output(job: &CronJobView) -> String {
    [
        format!("id: {}", job.id),
        format!("cron: {}", job.cron),
        format!("humanSchedule: {}", job.human_schedule),
        format!("recurring: {}", job.recurring),
        format!(
            "nextFireAt: {}",
            job.next_fire_at.as_deref().unwrap_or("null")
        ),
    ]
    .join("\n")
}

fn render_record(job: &CronJobView, now_ms: i64) -> (String, Value) {
    let age = age_days(now_ms, job.created_at);
    let next = job.next_fire_at.clone().unwrap_or_else(|| "null".into());
    let prompt_json =
        serde_json::to_string(&preview_prompt(&job.prompt)).unwrap_or_else(|_| "\"\"".into());
    let text = [
        format!("id: {}", job.id),
        format!("cron: {}", job.cron),
        format!("humanSchedule: {}", job.human_schedule),
        format!("prompt: {prompt_json}"),
        format!("nextFireAt: {next}"),
        format!("recurring: {}", job.recurring),
        format!("ageDays: {age:.2}"),
        format!("stale: {}", job.stale),
    ]
    .join("\n");
    let value = json!({
        "id": job.id,
        "cron": job.cron,
        "humanSchedule": job.human_schedule,
        "prompt": job.prompt,
        "nextFireAt": job.next_fire_at,
        "recurring": job.recurring,
        "ageDays": age,
        "stale": job.stale,
    });
    (text, value)
}

pub fn format_list_output(jobs: &[CronJobView], now_ms: i64) -> (String, Value) {
    let header = format!("cron_jobs: {}", jobs.len());
    if jobs.is_empty() {
        return (
            format!("{header}\nNo cron jobs scheduled."),
            json!({"cron_jobs": 0, "jobs": []}),
        );
    }
    let mut records = Vec::with_capacity(jobs.len());
    let mut values = Vec::with_capacity(jobs.len());
    for job in jobs {
        let (text, value) = render_record(job, now_ms);
        records.push(text);
        values.push(value);
    }
    (
        format!("{header}\n{}", records.join("\n---\n")),
        json!({"cron_jobs": jobs.len(), "jobs": values}),
    )
}

pub struct CronCreateTool {
    meta: ToolMeta,
}

impl CronCreateTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "CronCreate",
            CRON_CREATE_DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "cron": {
                        "type": "string",
                        "description": "Schedule: 5-field cron in local time (e.g. \"*/5 * * * *\"), duration (\"30m\"), every-phrase (\"every monday 9am\") or ISO one-shot."
                    },
                    "prompt": {
                        "type": "string",
                        "description": "The prompt to enqueue at each fire time. Limited to 8 KiB (UTF-8)."
                    },
                    "recurring": {
                        "type": "boolean",
                        "description": "true (default) = fire on every match until deleted or auto-expired after 7 days; false = fire once then auto-delete."
                    }
                },
                "required": ["cron", "prompt"]
            }),
        );
        meta.aliases = vec!["cron_create".into()];
        meta.read_only = false;
        meta.destructive = false;
        meta.concurrent_safe = false;
        meta.side_effect = SideEffect::External;
        Self { meta }
    }
}

impl Default for CronCreateTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for CronCreateTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(cron_raw) = args.get("cron").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'cron'");
        };
        let Some(prompt) = args.get("prompt").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'prompt'");
        };
        let normalized = cron_raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if normalized.is_empty() {
            return ToolResult::err("Invalid cron expression: cron expression is empty");
        }
        if prompt.trim().is_empty() {
            return ToolResult::err("Prompt must not be empty.");
        }
        if prompt.len() > CRON_MAX_PROMPT_BYTES {
            return ToolResult::err(format!(
                "Prompt exceeds {CRON_MAX_PROMPT_BYTES} bytes (got {}).",
                prompt.len()
            ));
        }
        let recurring = args
            .get("recurring")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let port = match port(ctx) {
            Ok(port) => port,
            Err(message) => return ToolResult::err(message),
        };
        match port.create(CronCreateRequest {
            cron: normalized,
            prompt: prompt.to_string(),
            recurring,
        }) {
            Ok(job) => ToolResult::ok(format_create_output(&job))
                .with_output(create_json(&job))
                .with_metadata(json!({"job_id": job.id})),
            Err(message) => ToolResult::err(message),
        }
    }
}

pub struct CronListTool {
    meta: ToolMeta,
}

impl CronListTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "CronList",
            CRON_LIST_DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {}
            }),
        );
        meta.aliases = vec!["cron_list".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.side_effect = SideEffect::None;
        Self { meta }
    }
}

impl Default for CronListTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for CronListTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, _args: Value, ctx: &ToolContext) -> ToolResult {
        let port = match port(ctx) {
            Ok(port) => port,
            Err(message) => return ToolResult::err(message),
        };
        match port.list() {
            Ok(jobs) => {
                let (text, output) = format_list_output(&jobs, port.now_ms());
                ToolResult::ok(text)
                    .with_output(output)
                    .with_metadata(json!({"cron_jobs": jobs.len()}))
            }
            Err(message) => ToolResult::err(message),
        }
    }
}

pub struct CronDeleteTool {
    meta: ToolMeta,
}

impl CronDeleteTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "CronDelete",
            CRON_DELETE_DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "id": {
                        "type": "string",
                        "description": "The 8-hex cron job id returned by CronCreate / CronList."
                    }
                },
                "required": ["id"]
            }),
        );
        meta.aliases = vec!["cron_delete".into()];
        meta.read_only = false;
        meta.destructive = true;
        meta.concurrent_safe = false;
        meta.side_effect = SideEffect::External;
        Self { meta }
    }
}

impl Default for CronDeleteTool {
    fn default() -> Self {
        Self::new()
    }
}

fn valid_job_id(id: &str) -> bool {
    id.len() == CRON_ID_LEN && id.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn invalid_id_message(id: &str) -> String {
    format!(
        "Invalid cron job id {id:?} — must be an 8-character hex id returned by CronCreate / CronList."
    )
}

#[async_trait]
impl Tool for CronDeleteTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(id) = args.get("id").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'id'");
        };
        let id = id.trim();
        if !valid_job_id(id) {
            return ToolResult::err(invalid_id_message(id));
        }
        let port = match port(ctx) {
            Ok(port) => port,
            Err(message) => return ToolResult::err(message),
        };
        match port.delete(id) {
            Ok(true) => ToolResult::ok(format!("Deleted cron job {id}."))
                .with_output(json!({"id": id, "deleted": true})),
            Ok(false) => ToolResult::err(format!("No cron job with id {id}.")),
            Err(message) => ToolResult::err(message),
        }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(Arc::new(CronCreateTool::new()));
    registry.register(Arc::new(CronListTool::new()));
    registry.register(Arc::new(CronDeleteTool::new()));
}
