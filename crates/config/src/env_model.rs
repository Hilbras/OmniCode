//! `OMNICODE_MODEL_*` environment-synthesized provider (spec 0029b).
//!
//! When `OMNICODE_MODEL_NAME` is set, a temporary provider and model override
//! are derived from the environment entirely in memory — they are never
//! written to `config.toml`. An explicit `-m` / session model override still
//! wins over the env model.

use crate::{Config, ConfigError, ModelOverrideSection, ProviderEntry};

pub const ENV_PROVIDER_KEY: &str = "__omnicode_env__";
pub const ENV_MODEL_ALIAS: &str = "__omnicode_env_model__";
pub const DEFAULT_MAX_CONTEXT_SIZE: u64 = 262_144;

/// Provider types accepted by `OMNICODE_MODEL_PROVIDER_TYPE`.
pub const ALLOWED_PROVIDER_TYPES: &[&str] = &[
    "omnicode",
    "anthropic",
    "openai",
    "openai-responses",
    "google",
    "vertex",
];

/// Synthesized env model configuration (never persisted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvModel {
    pub model: String,
    /// Normalized provider type (`omnicode`, `anthropic`, `openai`,
    /// `openai-responses`, `google`, `vertex`).
    pub provider_type: String,
    pub base_url: String,
    pub api_key: String,
    pub max_context_size: u64,
    pub max_output_size: Option<u64>,
    pub capabilities: Vec<String>,
    pub display_name: Option<String>,
    pub reasoning_key: Option<String>,
    pub adaptive_thinking: Option<bool>,
    pub thinking_effort: Option<String>,
}

/// Whether `OMNICODE_MODEL_NAME` is set non-empty (cheap configured check).
pub fn env_model_configured() -> bool {
    std::env::var("OMNICODE_MODEL_NAME")
        .ok()
        .is_some_and(|value| !value.trim().is_empty())
}

fn trimmed(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn parse_positive_int(raw: &str, var: &str) -> Result<u64, ConfigError> {
    raw.parse::<u64>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| {
            ConfigError::Parse(format!("{var} must be a positive integer, got \"{raw}\"."))
        })
}

fn parse_bool(raw: &str, var: &str) -> Result<bool, ConfigError> {
    match raw.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(ConfigError::Parse(format!(
            "{var} must be a boolean (true/false/1/0/yes/no/on/off), got \"{raw}\"."
        ))),
    }
}

fn normalize_provider_type(raw: Option<String>) -> Result<String, ConfigError> {
    let Some(raw) = raw else {
        return Ok("omnicode".to_string());
    };
    let normalized = match raw.to_ascii_lowercase().as_str() {
        "omnicode" => "omnicode",
        "anthropic" => "anthropic",
        "openai" | "openai-chat" | "openai_chat" => "openai",
        "openai-responses" | "openai_responses" | "responses" => "openai-responses",
        "google" | "google-genai" | "google_genai" | "gemini" => "google",
        "vertex" | "vertexai" | "vertex-ai" => "vertex",
        _ => {
            return Err(ConfigError::Parse(format!(
                "OMNICODE_MODEL_PROVIDER_TYPE must be one of {}, got \"{raw}\".",
                ALLOWED_PROVIDER_TYPES.join(", ")
            )));
        }
    };
    Ok(normalized.to_string())
}

fn default_base_url(provider_type: &str) -> &'static str {
    match provider_type {
        "anthropic" => "https://api.anthropic.com",
        "openai" | "openai-responses" => "https://api.openai.com/v1",
        "google" => "https://generativelanguage.googleapis.com/v1beta",
        "vertex" => "https://us-central1-aiplatform.googleapis.com",
        _ => "https://api.omnicode.com/coding/v1",
    }
}

fn wire_name(provider_type: &str) -> &'static str {
    match provider_type {
        "anthropic" => "anthropic",
        "openai" => "openai-chat",
        "openai-responses" => "openai-responses",
        "google" => "google-genai",
        "vertex" => "vertex-ai",
        _ => "openai-chat",
    }
}

fn auth_scheme(provider_type: &str) -> (&'static str, Option<&'static str>) {
    match provider_type {
        "anthropic" => ("api_key", None),
        "google" | "vertex" => ("custom_header", Some("x-goog-api-key")),
        _ => ("bearer", None),
    }
}

fn looks_local(base_url: &str) -> bool {
    let lower = base_url.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.contains("://localhost")
        || lower.contains("://127.")
        || lower.contains("://[::1]")
        || lower.contains("://10.")
        || lower.contains("://192.168.")
        || lower.contains("://172.16.")
        || lower.contains(".local")
}

/// Apply the `OMNICODE_MODEL_*` environment as an **in-memory** provider and
/// model override. Returns an unchanged clone when the env model is not
/// configured. The caller never writes the result back to `config.toml`.
pub fn apply_env_model(config: &Config) -> Result<Config, ConfigError> {
    let Some(env) = env_model_from_env()? else {
        return Ok(config.clone());
    };
    let mut out = config.clone();
    let (auth, header) = auth_scheme(&env.provider_type);
    out.providers.insert(
        ENV_PROVIDER_KEY.to_string(),
        ProviderEntry {
            base_url: env.base_url.clone(),
            auth: auth.to_string(),
            header: header.map(str::to_string),
            api_key_env: Some("OMNICODE_MODEL_API_KEY".to_string()),
            wire: Some(wire_name(&env.provider_type).to_string()),
            allow_private_network: looks_local(&env.base_url),
            ..ProviderEntry::default()
        },
    );
    let key = format!("{ENV_PROVIDER_KEY}/{}", env.model);
    out.models.insert(
        key,
        ModelOverrideSection {
            max_context_size: Some(env.max_context_size),
            max_output_size: env.max_output_size,
            thinking_effort: env.thinking_effort.clone(),
            capabilities: Some(env.capabilities.clone()),
            reasoning_key: env.reasoning_key.clone(),
            adaptive_thinking: env.adaptive_thinking,
            display_name: env.display_name.clone(),
        },
    );
    out.models.insert(
        ENV_MODEL_ALIAS.to_string(),
        ModelOverrideSection {
            max_context_size: Some(env.max_context_size),
            max_output_size: env.max_output_size,
            thinking_effort: env.thinking_effort.clone(),
            capabilities: Some(env.capabilities.clone()),
            reasoning_key: env.reasoning_key.clone(),
            adaptive_thinking: env.adaptive_thinking,
            display_name: env.display_name.clone(),
        },
    );
    out.model.provider = ENV_PROVIDER_KEY.to_string();
    out.model.model = env.model.clone();
    if let Some(effort) = env.thinking_effort {
        out.model.effort = effort;
    }
    Ok(out)
}

/// Parse and validate the `OMNICODE_MODEL_*` environment.
///
/// Returns `Ok(None)` when `OMNICODE_MODEL_NAME` is absent/blank. When it is
/// set, `OMNICODE_MODEL_API_KEY` is required and every supplied numeric/bool/
/// enum value must be valid (startup error otherwise).
pub fn env_model_from_env() -> Result<Option<EnvModel>, ConfigError> {
    let Some(model) = trimmed("OMNICODE_MODEL_NAME") else {
        return Ok(None);
    };
    let Some(api_key) = trimmed("OMNICODE_MODEL_API_KEY") else {
        return Err(ConfigError::Parse(
            "OMNICODE_MODEL_NAME is set but OMNICODE_MODEL_API_KEY is missing.".into(),
        ));
    };
    let provider_type = normalize_provider_type(trimmed("OMNICODE_MODEL_PROVIDER_TYPE"))?;
    let base_url = trimmed("OMNICODE_MODEL_BASE_URL")
        .unwrap_or_else(|| default_base_url(&provider_type).to_string());
    let max_context_size = match trimmed("OMNICODE_MODEL_MAX_CONTEXT_SIZE") {
        Some(raw) => parse_positive_int(&raw, "OMNICODE_MODEL_MAX_CONTEXT_SIZE")?,
        None => DEFAULT_MAX_CONTEXT_SIZE,
    };
    let max_output_size = match trimmed("OMNICODE_MODEL_MAX_OUTPUT_SIZE") {
        Some(raw) => Some(parse_positive_int(&raw, "OMNICODE_MODEL_MAX_OUTPUT_SIZE")?),
        None => None,
    };
    let capabilities = match trimmed("OMNICODE_MODEL_CAPABILITIES") {
        Some(raw) => raw
            .split(',')
            .map(|part| part.trim().to_ascii_lowercase())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>(),
        None => vec!["image_in".to_string(), "thinking".to_string()],
    };
    let adaptive_thinking = match trimmed("OMNICODE_MODEL_ADAPTIVE_THINKING") {
        Some(raw) => Some(parse_bool(&raw, "OMNICODE_MODEL_ADAPTIVE_THINKING")?),
        None => None,
    };
    Ok(Some(EnvModel {
        model,
        provider_type,
        base_url,
        api_key,
        max_context_size,
        max_output_size,
        capabilities,
        display_name: trimmed("OMNICODE_MODEL_DISPLAY_NAME"),
        reasoning_key: trimmed("OMNICODE_MODEL_REASONING_KEY"),
        adaptive_thinking,
        thinking_effort: trimmed("OMNICODE_MODEL_THINKING_EFFORT"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_url_defaults_cover_all_types() {
        assert_eq!(default_base_url("openai"), "https://api.openai.com/v1");
        assert_eq!(default_base_url("anthropic"), "https://api.anthropic.com");
        assert_eq!(
            default_base_url("google"),
            "https://generativelanguage.googleapis.com/v1beta"
        );
        assert_eq!(
            default_base_url("vertex"),
            "https://us-central1-aiplatform.googleapis.com"
        );
        assert_eq!(
            default_base_url("omnicode"),
            "https://api.omnicode.com/coding/v1"
        );
    }

    #[test]
    fn provider_type_aliases_normalize() {
        assert_eq!(normalize_provider_type(None).unwrap(), "omnicode");
        assert_eq!(
            normalize_provider_type(Some("openai_responses".into())).unwrap(),
            "openai-responses"
        );
        assert_eq!(
            normalize_provider_type(Some("gemini".into())).unwrap(),
            "google"
        );
        assert_eq!(
            normalize_provider_type(Some("vertexai".into())).unwrap(),
            "vertex"
        );
        assert!(normalize_provider_type(Some("bogus".into())).is_err());
    }
}
