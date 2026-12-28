//! Batch delegation (`Agent` `tasks[]`): parsing, images/vision gating,
//! prompt/output contracts, parallel execution, schema correction retry and
//! group result-delivery buckets (spec 0019c).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::ToolContext;
use crate::builtins::agent_schema;
use crate::ports::{SubagentOutcome, SubagentPort, SubagentRequest};

pub const MAX_TASK_IMAGES: usize = 8;
pub const DEFAULT_MAX_CONCURRENT_CHILDREN: usize = 10;

#[derive(Debug, Clone)]
pub struct BatchTask {
    pub index: usize,
    pub goal: String,
    pub context: Option<String>,
    pub output_schema: Option<Value>,
    pub images: Vec<String>,
    pub group: String,
}

#[derive(Debug, Clone)]
pub struct BatchOptions {
    pub subagent_type: Option<String>,
    pub model: Option<String>,
    pub run_in_background: bool,
}

fn vision_enabled(ctx: &ToolContext) -> bool {
    if let Some(flag) = ctx.facts.get("subagent_vision").and_then(Value::as_bool) {
        return flag;
    }
    std::env::var("OMNICODE_SUBAGENT_VISION")
        .ok()
        .is_some_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "on" | "yes"
            )
        })
}

/// Validate a top-level `images` argument plus the vision gate.
pub fn validate_images_arg(raw: &Value, ctx: &ToolContext) -> Result<Vec<String>, String> {
    let images = normalize_images(raw, "Agent")?;
    if !images.is_empty() && !vision_enabled(ctx) {
        return Err(
            "images require a vision-capable subagent model; vision is not enabled (set subagent_vision)."
                .into(),
        );
    }
    Ok(images)
}

/// Validate one images argument (array of ≤8 local paths / http(s) URLs).
pub fn normalize_images(raw: &Value, scope: &str) -> Result<Vec<String>, String> {
    let list: Vec<&Value> = match raw {
        Value::Array(items) => items.iter().collect(),
        Value::String(_) => vec![raw],
        _ => {
            return Err(format!(
                "{scope} 'images' must be an array of local file paths or http(s) URLs."
            ));
        }
    };
    if list.len() > MAX_TASK_IMAGES {
        return Err(format!(
            "{scope} has {} images; the per-task limit is {MAX_TASK_IMAGES}. Trim to the images the child actually needs to see.",
            list.len()
        ));
    }
    let mut cleaned = Vec::new();
    for item in list {
        let Some(text) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            return Err(format!(
                "{scope} 'images' entries must be non-empty strings (local file paths or http(s) URLs)."
            ));
        };
        let lower = text.to_ascii_lowercase();
        let allowed_remote = lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("data:image/");
        if text.contains("://") && !allowed_remote {
            return Err(format!(
                "{scope} image '{text}' must be a local file path or http(s) URL."
            ));
        }
        cleaned.push(text.to_string());
    }
    Ok(cleaned)
}

/// Derive a valid 3–5 word child description from a task goal.
pub fn derive_description(goal: &str, index: usize) -> String {
    let words: Vec<&str> = goal
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|w| !w.is_empty())
        .take(4)
        .collect();
    let mut out: Vec<String> = words.iter().map(|s| (*s).to_string()).collect();
    if out.len() < 3 {
        out.push("task".into());
    }
    while out.len() < 3 {
        out.push(format!("{}", index + 1));
    }
    out.into_iter().take(5).collect::<Vec<_>>().join(" ")
}

/// Parse and validate `tasks[]` (plus top-level images/group/output_schema fallbacks).
pub fn parse_tasks(args: &Value, ctx: &ToolContext) -> Result<Vec<BatchTask>, String> {
    let Some(raw_tasks) = args.get("tasks") else {
        return Err("provide either 'prompt' (single task) or 'tasks' (batch).".into());
    };
    let Some(items) = raw_tasks.as_array() else {
        return Err("tasks must be a JSON array of task objects.".into());
    };
    if items.is_empty() {
        return Err("tasks must contain at least one task.".into());
    }
    let max_children = ctx
        .facts
        .get("subagent_max_concurrent_children")
        .and_then(Value::as_u64)
        .map(|v| v as usize)
        .unwrap_or(DEFAULT_MAX_CONCURRENT_CHILDREN)
        .max(1);
    if items.len() > max_children {
        return Err(format!(
            "too many tasks: {} provided, max_concurrent_children is {max_children}.",
            items.len()
        ));
    }
    let top_group = args
        .get("group")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let top_images = match args.get("images") {
        Some(Value::Null) | None => None,
        Some(raw) => Some(normalize_images(raw, "Agent")?),
    };
    let top_schema = match args.get("output_schema") {
        Some(Value::Null) | None => None,
        Some(raw) => Some(agent_schema::coerce_output_schema(raw)?),
    };
    let single = items.len() == 1;
    let mut tasks = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            return Err(format!("task {index} must be an object."));
        };
        let goal = obj
            .get("goal")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("task {index} is missing a non-empty 'goal'."))?
            .to_string();
        let context = obj
            .get("context")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let schema = match obj.get("output_schema") {
            Some(Value::Null) | None => {
                if single {
                    top_schema.clone()
                } else {
                    None
                }
            }
            Some(raw) => Some(
                agent_schema::coerce_output_schema(raw).map_err(|e| format!("task {index} {e}"))?,
            ),
        };
        let images = match obj.get("images") {
            Some(Value::Null) | None => top_images.clone().unwrap_or_default(),
            Some(raw) => normalize_images(raw, &format!("task {index}"))?,
        };
        let group = obj
            .get("group")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| top_group.clone())
            .unwrap_or_else(|| "default".to_string());
        tasks.push(BatchTask {
            index,
            goal,
            context,
            output_schema: schema,
            images,
            group,
        });
    }
    let any_images = tasks.iter().any(|t| !t.images.is_empty());
    if any_images && !vision_enabled(ctx) {
        return Err(
            "images require a vision-capable subagent model; vision is not enabled (set subagent_vision)."
                .into(),
        );
    }
    Ok(tasks)
}

fn build_prompt(task: &BatchTask) -> String {
    let mut text = task.goal.clone();
    if let Some(context) = task.context.as_deref() {
        text.push_str("\n\nContext:\n");
        text.push_str(context);
    }
    if !task.images.is_empty() {
        text.push_str("\n\nAttached images:\n");
        for image in &task.images {
            text.push_str(&format!("- {image}\n"));
        }
    }
    if let Some(schema) = &task.output_schema {
        text = agent_schema::append_output_contract(&text, schema);
    }
    text
}

async fn finalize_task(
    port: &Arc<dyn SubagentPort>,
    task: &BatchTask,
    description: &str,
    outcome: Result<SubagentOutcome, String>,
) -> Value {
    match outcome {
        Err(error) => json!({
            "task_index": task.index,
            "agent_id": Value::Null,
            "subagent_type": Value::Null,
            "description": description,
            "status": "failed",
            "group": task.group,
            "goal": task.goal,
            "result": "",
            "raw_summary": "",
            "schema_valid": Value::Null,
            "schema_errors": [],
            "error": error,
        }),
        Ok(outcome) => {
            let mut entry = json!({
                "task_index": task.index,
                "agent_id": outcome.agent_id,
                "subagent_type": outcome.subagent_type,
                "description": description,
                "provider": outcome.provider,
                "model": outcome.model,
                "status": outcome.status,
                "group": task.group,
                "goal": task.goal,
                "result": outcome.result,
                "raw_summary": outcome.result,
                "schema_valid": Value::Null,
                "schema_errors": [],
                "retries": 0,
            });
            if let Some(schema) = &task.output_schema
                && outcome.status == "completed"
            {
                let raw = outcome.result.clone();
                let (mut valid, mut errors) = agent_schema::validate_output(&raw, schema);
                let mut final_text = raw.clone();
                let mut retries = 0u32;
                if !valid && !raw.trim().is_empty() {
                    let retry_prompt = agent_schema::append_output_contract(
                        &agent_schema::build_retry_message(&errors),
                        schema,
                    );
                    let retry_request = SubagentRequest {
                        prompt: retry_prompt,
                        description: description.to_string(),
                        subagent_type: None,
                        resume: Some(outcome.agent_id.clone()),
                        run_in_background: false,
                        model: None,
                        images: Vec::new(),
                        ..Default::default()
                    };
                    match port.spawn(retry_request).await {
                        Ok(retry) if retry.status == "completed" => {
                            retries = 1;
                            if !retry.result.trim().is_empty() {
                                final_text = retry.result.clone();
                            }
                            let (v2, e2) = agent_schema::validate_output(&final_text, schema);
                            valid = v2;
                            errors = e2;
                        }
                        Ok(retry) => {
                            errors.push(format!(
                                "correction retry did not complete (status: {})",
                                retry.status
                            ));
                        }
                        Err(err) => errors.push(format!("correction retry failed: {err}")),
                    }
                }
                entry["result"] = json!(final_text);
                entry["raw_summary"] = json!(raw);
                entry["schema_valid"] = json!(valid);
                entry["schema_errors"] = json!(errors);
                entry["retries"] = json!(retries);
            }
            entry
        }
    }
}

/// Execute all batch tasks in parallel (bounded by task count ≤ max children),
/// validate outputs, and build ordered results + group buckets.
pub async fn execute_batch(
    port: Arc<dyn SubagentPort>,
    tasks: Vec<BatchTask>,
    options: BatchOptions,
) -> Value {
    let mut set = tokio::task::JoinSet::new();
    for task in tasks {
        let port = port.clone();
        let options = options.clone();
        set.spawn(async move {
            let description = derive_description(&task.goal, task.index);
            let request = SubagentRequest {
                prompt: build_prompt(&task),
                description: description.clone(),
                subagent_type: options.subagent_type.clone(),
                resume: None,
                run_in_background: options.run_in_background,
                model: options.model.clone(),
                images: task.images.clone(),
                ..Default::default()
            };
            let outcome = port.spawn(request).await;
            let entry = finalize_task(&port, &task, &description, outcome).await;
            (task.index, task.group, entry)
        });
    }
    let mut collected: Vec<(usize, String, Value)> = Vec::new();
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(value) => collected.push(value),
            Err(err) => collected.push((
                usize::MAX,
                "default".into(),
                json!({
                    "task_index": usize::MAX,
                    "status": "failed",
                    "group": "default",
                    "error": format!("batch task panicked: {err}"),
                    "schema_valid": Value::Null,
                    "schema_errors": [],
                }),
            )),
        }
    }
    collected.sort_by_key(|(index, _, _)| *index);
    let mut groups: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for (_, group, entry) in &collected {
        groups.entry(group.clone()).or_default().push(entry.clone());
    }
    let results: Vec<Value> = collected.into_iter().map(|(_, _, entry)| entry).collect();
    json!({ "results": results, "groups": groups })
}
