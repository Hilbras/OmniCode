//! `AgentSwarm` argument validation (old `agent-swarm.ts` + `agentSwarmTool.ts`).

use serde_json::Value;

pub const PROMPT_TEMPLATE_PLACEHOLDER: &str = "{{item}}";
pub const MAX_AGENT_SWARM_SUBAGENTS: usize = 128;
pub const DEFAULT_SUBAGENT_TYPE: &str = "coder";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwarmKind {
    Spawn,
    Resume,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmTaskSpec {
    /// 1-based index in the result + UI order.
    pub index: u32,
    pub kind: SwarmKind,
    /// Original item value filled into the template (spawn tasks only).
    pub item: Option<String>,
    /// Existing subagent id (resume tasks only).
    pub agent_id: Option<String>,
    pub prompt: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmArgs {
    pub description: String,
    pub subagent_type: Option<String>,
    pub model: Option<String>,
    pub tasks: Vec<SwarmTaskSpec>,
}

fn optional_string(
    obj: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<String>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            Ok((!trimmed.is_empty()).then(|| trimmed.to_string()))
        }
        Some(_) => Err(format!("{key} must be a string.")),
    }
}

fn reject_unknown_keys(obj: &serde_json::Map<String, Value>) -> Result<(), String> {
    const ALLOWED: [&str; 6] = [
        "description",
        "subagent_type",
        "prompt_template",
        "items",
        "resume_agent_ids",
        "model",
    ];
    for key in obj.keys() {
        if !ALLOWED.contains(&key.as_str()) {
            return Err(format!(
                "unrecognized key '{key}' for AgentSwarm; allowed: description, subagent_type, prompt_template, items, resume_agent_ids, model."
            ));
        }
    }
    Ok(())
}

/// Parse + validate `AgentSwarm` arguments before any child starts.
pub fn parse_swarm_args(args: &Value) -> Result<SwarmArgs, String> {
    let Some(obj) = args.as_object() else {
        return Err("AgentSwarm arguments must be a JSON object.".into());
    };
    reject_unknown_keys(obj)?;
    let description = match obj.get("description").and_then(Value::as_str) {
        Some(text) if !text.trim().is_empty() => text.trim().to_string(),
        _ => return Err("description is required and must not be empty.".into()),
    };
    let subagent_type = optional_string(obj, "subagent_type")?;
    let model = optional_string(obj, "model")?;
    let prompt_template = optional_string(obj, "prompt_template")?;

    let mut items: Vec<String> = Vec::new();
    if let Some(raw) = obj.get("items")
        && !raw.is_null()
    {
        let Some(array) = raw.as_array() else {
            return Err("items must be an array of strings.".into());
        };
        for (i, item) in array.iter().enumerate() {
            let Some(text) = item.as_str() else {
                return Err(format!("items[{i}] must be a string."));
            };
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Err(format!("items[{i}] must not be empty."));
            }
            items.push(trimmed.to_string());
        }
    }

    let mut resumes: Vec<(String, String)> = Vec::new();
    if let Some(raw) = obj.get("resume_agent_ids")
        && !raw.is_null()
    {
        let Some(map) = raw.as_object() else {
            return Err("resume_agent_ids must be an object mapping agent id to prompt.".into());
        };
        for (agent_id, prompt) in map {
            let agent_id = agent_id.trim();
            if agent_id.is_empty() {
                return Err("resume_agent_ids keys must be non-empty agent ids.".into());
            }
            let Some(prompt) = prompt.as_str().map(str::trim).filter(|p| !p.is_empty()) else {
                return Err(format!(
                    "resume_agent_ids['{agent_id}'] must be a non-empty prompt string."
                ));
            };
            resumes.push((agent_id.to_string(), prompt.to_string()));
        }
    }

    let total = items.len() + resumes.len();
    if resumes.is_empty() && items.len() < 2 {
        return Err(
            "AgentSwarm requires at least 2 items unless resume_agent_ids is provided.".into(),
        );
    }
    if total > MAX_AGENT_SWARM_SUBAGENTS {
        return Err(format!(
            "AgentSwarm supports at most {MAX_AGENT_SWARM_SUBAGENTS} subagents."
        ));
    }
    if !items.is_empty() && prompt_template.is_none() {
        return Err("prompt_template is required when items are provided.".into());
    }
    if let Some(template) = &prompt_template
        && !template.contains(PROMPT_TEMPLATE_PLACEHOLDER)
    {
        return Err(format!(
            "prompt_template must include the {PROMPT_TEMPLATE_PLACEHOLDER} placeholder."
        ));
    }

    let mut tasks: Vec<SwarmTaskSpec> = Vec::with_capacity(total);
    for (agent_id, prompt) in resumes {
        let index = tasks.len() as u32 + 1;
        tasks.push(SwarmTaskSpec {
            index,
            kind: SwarmKind::Resume,
            item: None,
            agent_id: Some(agent_id),
            prompt,
        });
    }
    let template = prompt_template.unwrap_or_default();
    let mut seen_prompts: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    for (item_pos, item) in items.into_iter().enumerate() {
        let prompt = template
            .split(PROMPT_TEMPLATE_PLACEHOLDER)
            .collect::<Vec<_>>()
            .join(&item);
        if let Some(previous) = seen_prompts.get(&prompt) {
            return Err(format!(
                "Duplicate subagent prompts from items {previous} and {}. AgentSwarm requires distinct subagents.",
                item_pos + 1
            ));
        }
        seen_prompts.insert(prompt.clone(), item_pos + 1);
        let index = tasks.len() as u32 + 1;
        tasks.push(SwarmTaskSpec {
            index,
            kind: SwarmKind::Spawn,
            item: Some(item),
            agent_id: None,
            prompt,
        });
    }
    Ok(SwarmArgs {
        description,
        subagent_type,
        model,
        tasks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base() -> Value {
        json!({
            "description": "Review files",
            "prompt_template": "Review {{item}}",
            "items": ["src/a.ts", "src/b.ts"]
        })
    }

    #[test]
    fn validates_counts_template_and_duplicates() {
        let parsed = parse_swarm_args(&base()).unwrap();
        assert_eq!(parsed.tasks.len(), 2);
        assert_eq!(parsed.tasks[0].prompt, "Review src/a.ts");
        assert_eq!(parsed.tasks[1].index, 2);

        let mut one = base();
        one["items"] = json!(["src/a.ts"]);
        assert!(
            parse_swarm_args(&one)
                .unwrap_err()
                .contains("at least 2 items")
        );

        let mut no_template = base();
        no_template
            .as_object_mut()
            .unwrap()
            .remove("prompt_template");
        assert!(
            parse_swarm_args(&no_template)
                .unwrap_err()
                .contains("prompt_template is required")
        );

        let mut bad_template = base();
        bad_template["prompt_template"] = json!("Review file");
        assert!(
            parse_swarm_args(&bad_template)
                .unwrap_err()
                .contains("{{item}}")
        );

        let mut dup = base();
        dup["items"] = json!(["src/a.ts", "src/a.ts"]);
        assert!(
            parse_swarm_args(&dup)
                .unwrap_err()
                .contains("Duplicate subagent prompts")
        );

        let mut too_many = base();
        too_many["items"] = json!((0..129).map(|i| format!("src/{i}.ts")).collect::<Vec<_>>());
        assert!(
            parse_swarm_args(&too_many)
                .unwrap_err()
                .contains("at most 128")
        );
    }

    #[test]
    fn resume_only_is_allowed_and_comes_first() {
        let parsed = parse_swarm_args(&json!({
            "description": "Resume work",
            "resume_agent_ids": {"agent-1": "continue"}
        }))
        .unwrap();
        assert_eq!(parsed.tasks.len(), 1);
        assert_eq!(parsed.tasks[0].kind, SwarmKind::Resume);
        assert_eq!(parsed.tasks[0].agent_id.as_deref(), Some("agent-1"));
        assert!(parsed.tasks[0].item.is_none());
    }
}
