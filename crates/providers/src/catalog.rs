//! Remote model catalogs: models.dev `api.json` (known third-party providers)
//! and custom `api.json` registries. Parsing is pure (testable offline); the
//! TUI fetches through the egress client and then applies via `apply_*`.

use serde_json::Value;

use crate::error::ProviderError;
use crate::types::Wire;

/// Default models.dev catalog URL (same as the old TUI).
pub const DEFAULT_CATALOG_URL: &str = "https://models.dev/api.json";

/// Resolved import plan for one models.dev provider entry.
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogImport {
    pub provider_id: String,
    pub label: String,
    pub wire: Wire,
    pub base_url: String,
    pub api_key_env: Option<String>,
    pub models: Vec<String>,
    /// True when the wire was guessed instead of declared (warn the user).
    pub guessed: bool,
}

/// Parse a models.dev-shaped catalog: `{ providerId: { id, name, api, type, npm, env, models } }`.
/// Entries with unsupported wires or no models are skipped.
pub fn parse_catalog(value: &Value) -> Vec<CatalogImport> {
    let Some(map) = value.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, entry) in map {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let provider_id = obj
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(key.as_str())
            .to_string();
        let label = obj
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&provider_id)
            .to_string();
        let mut base_url = obj
            .get("api")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        // models.dev omits `api` for providers that use their official SDK
        // (openai, anthropic, google, groq, cohere, ...). Fall back to our
        // built-in preset endpoint so importing from the catalog still yields
        // a usable provider instead of an empty base URL.
        if base_url.is_empty()
            && let Some(preset) = crate::presets::preset(&provider_id)
        {
            base_url = preset.base_url.to_string();
        }
        let (wire, guessed) = resolve_catalog_wire(&provider_id, obj);
        let models = catalog_models(obj);
        if models.is_empty() {
            continue;
        }
        let api_key_env = obj
            .get("env")
            .and_then(|v| v.as_array())
            .and_then(|a| a.iter().find_map(|v| v.as_str()))
            .map(|s| s.to_string());
        out.push(CatalogImport {
            provider_id,
            label,
            wire,
            base_url,
            api_key_env,
            models,
            guessed,
        });
    }
    out.sort_by(|a, b| {
        a.label
            .to_ascii_lowercase()
            .cmp(&b.label.to_ascii_lowercase())
    });
    out
}

fn resolve_catalog_wire(provider_id: &str, obj: &serde_json::Map<String, Value>) -> (Wire, bool) {
    if let Some(kind) = obj.get("type").and_then(|v| v.as_str())
        && let Some(wire) = parse_wire_name(kind)
    {
        return (wire, false);
    }
    let npm = obj.get("npm").and_then(|v| v.as_str()).unwrap_or("");
    if npm.contains("anthropic") {
        return (Wire::Anthropic, false);
    }
    if npm.contains("google") && npm.contains("vertex") {
        return (Wire::VertexAi, false);
    }
    if npm.contains("google") && npm.contains("genai") {
        return (Wire::GoogleGenAi, false);
    }
    if npm.contains("openai") {
        // models.dev openai-compatible SDK package.
        return (Wire::OpenAiChat, false);
    }
    if let Some(base) = obj.get("api").and_then(|v| v.as_str()) {
        let inferred = crate::presets::infer_wire(provider_id, base, "");
        if inferred != Wire::OpenAiChat || crate::presets::preset(provider_id).is_some() {
            return (inferred, true);
        }
    }
    (Wire::OpenAiChat, true)
}

/// Parse a wire name used in catalogs/configs (`openai`, `anthropic`, ...).
pub fn parse_wire_name(name: &str) -> Option<Wire> {
    match name.trim().to_ascii_lowercase().as_str() {
        "openai" | "openai-chat" | "openai_chat" => Some(Wire::OpenAiChat),
        "openai_responses" | "openai-responses" | "responses" => Some(Wire::OpenAiResponses),
        "anthropic" => Some(Wire::Anthropic),
        "google-genai" | "google_genai" | "google" | "gemini" => Some(Wire::GoogleGenAi),
        "vertex" | "vertexai" | "vertex-ai" | "vertex_ai" | "aiplatform" => Some(Wire::VertexAi),
        _ => None,
    }
}

fn catalog_models(obj: &serde_json::Map<String, Value>) -> Vec<String> {
    let Some(models) = obj.get("models").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, model) in models {
        let id = model
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(key.as_str());
        if is_usable_chat_model(model) {
            out.push(id.to_string());
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Drop embedding-only, non-text-output, deprecated and alpha entries.
fn is_usable_chat_model(model: &Value) -> bool {
    if let Some(status) = model.get("status").and_then(|v| v.as_str())
        && (status == "deprecated" || status == "alpha")
    {
        return false;
    }
    if let Some(outputs) = model
        .get("modalities")
        .and_then(|m| m.get("output"))
        .and_then(|v| v.as_array())
        && !outputs.iter().any(|v| v.as_str() == Some("text"))
    {
        return false;
    }
    let lower = model
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    !(lower.contains("embedding") || lower.contains("embed"))
}

/// One provider entry parsed from a custom registry `api.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct RegistryProvider {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub wire: Wire,
    pub api_key_env: Option<String>,
    pub models: Vec<String>,
}

/// Parse a custom registry document: a JSON object keyed by provider id with
/// `{id, name, api, type, env?, models: {key: {id, ...}}}`.
/// Invalid entries are skipped; returns `Err` when the document is not an object.
pub fn parse_registry(value: &Value) -> Result<Vec<RegistryProvider>, ProviderError> {
    let Some(map) = value.as_object() else {
        return Err(ProviderError::Decode(
            "registry response must be a JSON object keyed by provider id".into(),
        ));
    };
    let mut out = Vec::new();
    for (key, entry) in map {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let id = obj
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(key.as_str());
        let name = obj
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        let base_url = obj
            .get("api")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if base_url.is_empty() || !obj.get("models").map(|m| m.is_object()).unwrap_or(false) {
            continue;
        }
        let Some(wire) = obj
            .get("type")
            .and_then(|v| v.as_str())
            .and_then(parse_wire_name)
        else {
            continue;
        };
        let models: Vec<String> = obj
            .get("models")
            .and_then(|v| v.as_object())
            .map(|m| {
                m.iter()
                    .map(|(k, v)| {
                        v.get("id")
                            .and_then(|id| id.as_str())
                            .filter(|s| !s.is_empty())
                            .unwrap_or(k.as_str())
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default();
        if models.is_empty() {
            continue;
        }
        let api_key_env = obj
            .get("env")
            .and_then(|v| v.as_array())
            .and_then(|a| a.iter().find_map(|v| v.as_str()))
            .map(|s| s.to_string());
        out.push(RegistryProvider {
            id: id.to_string(),
            name: name.to_string(),
            base_url,
            wire,
            api_key_env,
            models,
        });
    }
    Ok(out)
}

/// Merge discovered model ids into an existing list (keeps prior order,
/// appends new ids, drops nothing).
pub fn merge_models(existing: &[String], discovered: &[String]) -> Vec<String> {
    let mut out: Vec<String> = existing.to_vec();
    for m in discovered {
        if !out.iter().any(|e| e == m) {
            out.push(m.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_models_dev_catalog_shapes() {
        let doc = json!({
            "openai": {
                "id": "openai",
                "name": "OpenAI",
                "api": "https://api.openai.com/v1",
                "npm": "@ai-sdk/openai",
                "env": ["OPENAI_API_KEY"],
                "models": {
                    "gpt-5": {"id": "gpt-5", "name": "GPT-5", "tool_call": true},
                    "text-embedding-3": {"id": "text-embedding-3"},
                    "old-model": {"id": "old-model", "status": "deprecated"}
                }
            },
            "anthropic": {
                "id": "anthropic",
                "name": "Anthropic",
                "api": "https://api.anthropic.com",
                "npm": "@ai-sdk/anthropic",
                "models": {"claude-sonnet-4-5": {"id": "claude-sonnet-4-5"}}
            },
            "empty": {"id": "empty", "name": "Empty", "api": "https://x", "models": {}}
        });
        let imports = parse_catalog(&doc);
        assert_eq!(imports.len(), 2);
        let anthropic = imports
            .iter()
            .find(|i| i.provider_id == "anthropic")
            .unwrap();
        assert_eq!(anthropic.wire, Wire::Anthropic);
        assert_eq!(anthropic.api_key_env, None);
        assert_eq!(anthropic.models, vec!["claude-sonnet-4-5"]);
        let openai = imports.iter().find(|i| i.provider_id == "openai").unwrap();
        assert_eq!(openai.wire, Wire::OpenAiChat);
        assert_eq!(openai.models, vec!["gpt-5"]);
    }

    #[test]
    fn catalog_entry_without_api_falls_back_to_builtin_preset_endpoint() {
        let doc = json!({
            "anthropic": {
                "id": "anthropic",
                "name": "Anthropic",
                "npm": "@ai-sdk/anthropic",
                "models": {"claude-sonnet-4-5": {"id": "claude-sonnet-4-5"}}
            }
        });
        let imports = parse_catalog(&doc);
        let anthropic = imports
            .iter()
            .find(|i| i.provider_id == "anthropic")
            .expect("anthropic imported");
        assert_eq!(anthropic.base_url, "https://api.anthropic.com");
    }

    #[test]
    fn parses_registry_and_skips_invalid_entries() {
        let doc = json!({
            "acme": {
                "id": "acme",
                "name": "Acme AI",
                "api": "https://api.acme.test/v1",
                "type": "openai",
                "env": ["ACME_API_KEY"],
                "models": {"fast": {"id": "acme-fast"}, "smart": {"id": "acme-smart"}}
            },
            "claude-gw": {
                "id": "claude-gw",
                "name": "Claude Gateway",
                "api": "https://gw.example/v1",
                "type": "anthropic",
                "models": {"c1": {"id": "claude-sonnet-4-5"}}
            },
            "bad-type": {"id": "bad-type", "name": "Bad", "api": "https://x", "type": "bogus", "models": {"m": {"id": "m"}}},
            "no-models": {"id": "no-models", "name": "None", "api": "https://x", "type": "openai", "models": {}}
        });
        let providers = parse_registry(&doc).unwrap();
        assert_eq!(providers.len(), 2);
        let acme = providers.iter().find(|p| p.id == "acme").unwrap();
        assert_eq!(acme.wire, Wire::OpenAiChat);
        assert_eq!(acme.models, vec!["acme-fast", "acme-smart"]);
        assert_eq!(acme.api_key_env.as_deref(), Some("ACME_API_KEY"));
        let gw = providers.iter().find(|p| p.id == "claude-gw").unwrap();
        assert_eq!(gw.wire, Wire::Anthropic);
        assert!(parse_registry(&json!([1, 2])).is_err());
    }

    #[test]
    fn merge_models_preserves_existing_and_appends_new() {
        let merged = merge_models(
            &["a".to_string(), "b".to_string()],
            &["b".to_string(), "c".to_string()],
        );
        assert_eq!(merged, vec!["a", "b", "c"]);
    }
}
