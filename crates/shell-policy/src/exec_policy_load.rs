//! Exec-policy loading and rule compilation (old `execPolicy.ts` load half):
//! validation of the data-only JSON policy, rule compilation, and example
//! verification.

use crate::canonical::{canonical_token_text, split_canonical};

use crate::exec_policy::{
    CompiledExecRule, ExecDecision, ExecPolicy, ExecPolicyLoadError, ExecRuleExample, ExecRuleSpec,
    PrefixPart, PrefixSpec, match_exec_policy, match_specificity, resolve_argv,
};

pub(crate) fn as_decision(
    value: &serde_json::Value,
    path: &str,
    field: &str,
) -> Result<ExecDecision, ExecPolicyLoadError> {
    match value.as_str() {
        Some("allow") => Ok(ExecDecision::Allow),
        Some("prompt") => Ok(ExecDecision::Prompt),
        Some("prompt-user") => Ok(ExecDecision::PromptUser),
        Some("forbidden") => Ok(ExecDecision::Forbidden),
        _ => Err(ExecPolicyLoadError::new(
            path,
            format!("{field} must be one of allow, prompt, prompt-user, forbidden"),
        )),
    }
}

pub(crate) fn split_prefix_text(text: &str) -> Vec<String> {
    split_canonical(text)
}

pub(crate) fn compile_rule(
    raw: &serde_json::Value,
    path: &str,
) -> Result<CompiledExecRule, ExecPolicyLoadError> {
    let Some(obj) = raw.as_object() else {
        return Err(ExecPolicyLoadError::new(path, "rule must be an object"));
    };
    let Some(decision_value) = obj.get("decision") else {
        return Err(ExecPolicyLoadError::new(
            path,
            "decision must be one of allow, prompt, prompt-user, forbidden",
        ));
    };
    let decision = as_decision(decision_value, path, "decision")?;
    let prefix_argv = normalize_prefix(obj.get("prefix"), path)?;
    let alternatives = normalize_alternatives(obj.get("alternatives"), path)?;
    let alternatives_vec = alternatives.clone().unwrap_or_default();
    if prefix_argv.is_none() && alternatives_vec.is_empty() {
        return Err(ExecPolicyLoadError::new(
            path,
            "rule needs prefix or alternatives",
        ));
    }
    if alternatives_vec.iter().any(|a| a.is_empty()) {
        return Err(ExecPolicyLoadError::new(path, "empty alternative"));
    }
    let hosts = match obj.get("hosts") {
        None | Some(serde_json::Value::Null) => None,
        Some(value) => {
            let Some(items) = value.as_array() else {
                return Err(ExecPolicyLoadError::new(
                    path,
                    "hosts must be a non-empty array of non-empty strings",
                ));
            };
            if items.is_empty()
                || items
                    .iter()
                    .any(|h| h.as_str().map(|s| s.trim().is_empty()).unwrap_or(true))
            {
                return Err(ExecPolicyLoadError::new(
                    path,
                    "hosts must be a non-empty array of non-empty strings",
                ));
            }
            if decision != ExecDecision::Allow {
                return Err(ExecPolicyLoadError::new(
                    path,
                    format!(
                        "hosts requires an allow decision, not {}",
                        decision.as_str()
                    ),
                ));
            }
            Some(
                items
                    .iter()
                    .map(|h| canonical_token_text(h.as_str().unwrap_or("")))
                    .collect::<Vec<_>>(),
            )
        }
    };
    let examples = normalize_examples(obj.get("examples"), path)?;
    let sticky = obj.get("sticky").and_then(|v| v.as_bool()).unwrap_or(false);
    let alternative_depth = alternatives
        .as_ref()
        .map(|a| a.iter().map(Vec::len).max().unwrap_or(0))
        .unwrap_or(0);
    let spec = ExecRuleSpec {
        prefix: prefix_spec_from_raw(obj.get("prefix"), path)?,
        alternatives: alternatives.clone().unwrap_or_default(),
        decision,
        hosts: hosts.clone(),
        sticky: sticky.then_some(true),
        examples: examples.clone().unwrap_or_default(),
        note: obj.get("note").and_then(|v| v.as_str()).map(str::to_string),
    };
    Ok(CompiledExecRule {
        decision,
        sticky,
        hosts: hosts.unwrap_or_default(),
        spec,
        alternative_depth,
        prefix_argv: prefix_argv
            .unwrap_or_default()
            .iter()
            .map(|t| canonical_token_text(t))
            .collect(),
        alternatives: alternatives
            .unwrap_or_default()
            .iter()
            .map(|argv| argv.iter().map(|t| canonical_token_text(t)).collect())
            .collect(),
    })
}

fn prefix_spec_from_raw(
    raw: Option<&serde_json::Value>,
    path: &str,
) -> Result<Option<PrefixSpec>, ExecPolicyLoadError> {
    let Some(value) = raw else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    if let Some(text) = value.as_str() {
        return Ok(Some(PrefixSpec::One(text.to_string())));
    }
    let Some(items) = value.as_array() else {
        return Err(ExecPolicyLoadError::new(
            path,
            "prefix must be a string or array",
        ));
    };
    let mut parts = Vec::with_capacity(items.len());
    for item in items {
        if let Some(text) = item.as_str() {
            parts.push(PrefixPart::Text(text.to_string()));
        } else if let Some(tokens) = item.as_array() {
            let mut list = Vec::with_capacity(tokens.len());
            for token in tokens {
                let Some(text) = token.as_str() else {
                    return Err(ExecPolicyLoadError::new(
                        path,
                        "prefix entries must be strings or arrays",
                    ));
                };
                list.push(text.to_string());
            }
            parts.push(PrefixPart::Tokens(list));
        } else {
            return Err(ExecPolicyLoadError::new(
                path,
                "prefix entries must be strings or arrays",
            ));
        }
    }
    Ok(Some(PrefixSpec::Many(parts)))
}

fn normalize_prefix(
    raw: Option<&serde_json::Value>,
    path: &str,
) -> Result<Option<Vec<String>>, ExecPolicyLoadError> {
    let Some(value) = raw else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    if let Some(text) = value.as_str() {
        let tokens = split_prefix_text(text);
        return Ok((!tokens.is_empty()).then_some(tokens));
    }
    let Some(items) = value.as_array() else {
        return Err(ExecPolicyLoadError::new(
            path,
            "prefix must be a string or array",
        ));
    };
    let mut tokens: Vec<String> = Vec::new();
    for item in items {
        if let Some(text) = item.as_str() {
            tokens.extend(split_prefix_text(text));
        } else if let Some(parts) = item.as_array() {
            for part in parts {
                let Some(text) = part.as_str() else {
                    return Err(ExecPolicyLoadError::new(
                        path,
                        "prefix entries must be strings or arrays",
                    ));
                };
                tokens.push(text.to_string());
            }
        } else {
            return Err(ExecPolicyLoadError::new(
                path,
                "prefix entries must be strings or arrays",
            ));
        }
    }
    Ok((!tokens.is_empty()).then_some(tokens))
}

fn normalize_alternatives(
    raw: Option<&serde_json::Value>,
    path: &str,
) -> Result<Option<Vec<Vec<String>>>, ExecPolicyLoadError> {
    let Some(value) = raw else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let Some(items) = value.as_array() else {
        return Err(ExecPolicyLoadError::new(
            path,
            "alternatives must be an array",
        ));
    };
    let mut out = Vec::with_capacity(items.len());
    for entry in items {
        let Some(parts) = entry.as_array() else {
            return Err(ExecPolicyLoadError::new(
                path,
                "each alternative must be a string array",
            ));
        };
        let mut tokens = Vec::new();
        for part in parts {
            let Some(text) = part.as_str() else {
                return Err(ExecPolicyLoadError::new(
                    path,
                    "each alternative must be a string array",
                ));
            };
            tokens.extend(split_canonical(text));
        }
        out.push(tokens);
    }
    Ok(Some(out))
}

fn normalize_examples(
    raw: Option<&serde_json::Value>,
    path: &str,
) -> Result<Option<Vec<ExecRuleExample>>, ExecPolicyLoadError> {
    let Some(value) = raw else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let Some(items) = value.as_array() else {
        return Err(ExecPolicyLoadError::new(path, "examples must be an array"));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(obj) = item.as_object() else {
            return Err(ExecPolicyLoadError::new(
                path,
                "example needs command and matches",
            ));
        };
        let Some(command) = obj.get("command").and_then(|v| v.as_str()) else {
            return Err(ExecPolicyLoadError::new(
                path,
                "example needs command and matches",
            ));
        };
        let Some(matches) = obj.get("matches").and_then(|v| v.as_bool()) else {
            return Err(ExecPolicyLoadError::new(
                path,
                "example needs command and matches",
            ));
        };
        out.push(ExecRuleExample {
            command: command.to_string(),
            matches,
        });
    }
    Ok(Some(out))
}

pub(crate) fn verify_examples(
    rule: &CompiledExecRule,
    path: &str,
    opaque: ExecDecision,
    policy: &ExecPolicy,
) -> Result<(), ExecPolicyLoadError> {
    for example in &rule.spec.examples {
        let argv = resolve_argv(&example.command, false);
        let self_match = argv.as_ref().and_then(|argv| {
            let normalized: Vec<String> = argv.iter().map(|t| canonical_token_text(t)).collect();
            let executable = normalized.first().cloned().unwrap_or_default();
            match_specificity(rule, &executable, &normalized)
        });
        if example.matches {
            if self_match.is_none() {
                return Err(ExecPolicyLoadError::new(
                    path,
                    format!("example \"{}\" does not match its rule", example.command),
                ));
            }
            let winner = match_exec_policy(
                &example.command,
                &ExecPolicy {
                    rules: policy.rules.clone(),
                    opaque,
                },
                false,
            );
            let same = match (&winner.rule, rule) {
                (Some(winner_rule), _) => std::ptr::eq(winner_rule, rule) || winner_rule == rule,
                _ => false,
            };
            if !same {
                return Err(ExecPolicyLoadError::new(
                    path,
                    format!(
                        "example \"{}\" is shadowed by another rule",
                        example.command
                    ),
                ));
            }
        } else if self_match.is_some() {
            return Err(ExecPolicyLoadError::new(
                path,
                format!(
                    "example \"{}\" matches but is marked not-matching",
                    example.command
                ),
            ));
        }
    }
    Ok(())
}
