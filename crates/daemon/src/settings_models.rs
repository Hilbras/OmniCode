//! Typed request/response models of the settings routes (spec 0025d):
//! config, providers/models, skills, tools and MCP.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `GET /api/v1/config`: the effective document, redacted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConfigResponse {
    /// Effective redacted config sections (`[providers.x]` becomes `providers.x`).
    pub sections: omnicode_config::Config,
    /// Top-level sections locked by the managed document.
    pub managed: Vec<String>,
    pub user_path: String,
    pub managed_path: Option<String>,
}

/// `PUT /api/v1/config`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConfigPatch {
    /// `{ section: { field: value } }`; tables merge, anything else replaces.
    pub set: Option<Value>,
    /// Dotted paths to remove (e.g. `model.model`).
    #[serde(default)]
    pub unset: Vec<String>,
}

/// One vendor preset or configured `[providers.<id>]` entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProviderView {
    pub id: String,
    pub label: String,
    pub base_url: String,
    pub wire: String,
    pub auth: String,
    pub header: Option<String>,
    /// Environment variable naming the API key (the key itself never appears).
    pub api_key_env: Option<String>,
    pub models: Vec<String>,
    /// A vendor preset exists for this id.
    pub preset: bool,
    /// The user document has a `[providers.<id>]` entry.
    pub configured: bool,
    /// A credential resolves (environment or credential store).
    pub has_key: bool,
    /// `provider.use` is denied by policy.
    pub denied: bool,
}

/// `GET /api/v1/providers`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProvidersResponse {
    pub providers: Vec<ProviderView>,
    /// The whole `providers` section is locked by the managed document.
    pub managed: bool,
}

/// `POST /api/v1/providers`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProviderBody {
    /// Defaults to a id derived from the base URL.
    pub id: Option<String>,
    pub base_url: String,
    /// `openai-chat` | `openai-responses` | `anthropic` | `google-genai` | `vertex-ai`.
    pub wire: Option<String>,
    /// `api_key` | `bearer` | `custom_header` | `none`.
    pub auth: Option<String>,
    pub header: Option<String>,
    pub api_key_env: Option<String>,
    /// Stored in the credential store, never in `config.toml`.
    pub api_key: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    pub allow_private_network: Option<bool>,
}

/// `PATCH /api/v1/providers/{id}`: only the present fields change; an empty
/// `api_key` removes the stored credential.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProviderPatch {
    pub base_url: Option<String>,
    pub wire: Option<String>,
    pub auth: Option<String>,
    pub header: Option<String>,
    pub api_key_env: Option<String>,
    pub api_key: Option<String>,
    pub models: Option<Vec<String>>,
    pub allow_private_network: Option<bool>,
}

/// `POST /api/v1/providers/{id}/check` body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckBody {
    /// Defaults to the entry's first model.
    pub model: Option<String>,
}

/// Result of resolving a provider exactly as a turn would.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProviderCheck {
    pub id: String,
    pub ok: bool,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub has_key: bool,
    pub error: Option<String>,
}

/// `GET|POST /api/v1/providers/{id}/models(/refresh)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiscoveredModels {
    pub id: String,
    pub models: Vec<String>,
    /// Models the discovery added to the entry (empty unless saved).
    pub added: Vec<String>,
    pub saved: bool,
}

/// `GET /api/v1/models`: the offline catalog (presets + configured entries).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelsCatalog {
    /// `provider/model`; unset when `[model].model` is empty.
    pub default: Option<String>,
    pub providers: Vec<ProviderModels>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProviderModels {
    pub id: String,
    pub models: Vec<ModelRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelRef {
    pub id: String,
    /// `provider/model` alias usable as `[model].model`.
    pub alias: String,
}

/// `POST /api/v1/models/refresh`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RefreshSummary {
    pub refreshed: Vec<DiscoveredModels>,
    pub failed: Vec<ProviderFailure>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProviderFailure {
    pub id: String,
    pub error: String,
}

/// `?cwd=` of the skills routes (defaults to the daemon home).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CwdQuery {
    pub cwd: Option<String>,
}

/// One skill of the catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillView {
    pub name: String,
    pub description: String,
    pub when_to_use: Option<String>,
    pub source: String,
    pub trust: String,
    pub path: String,
    pub disable_model_invocation: bool,
}

/// `GET /api/v1/skills`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillsResponse {
    pub skills: Vec<SkillView>,
    pub cwd: String,
}

/// `GET /api/v1/skills/{name}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillDetail {
    pub skill: SkillView,
    pub body: String,
}

/// `POST /api/v1/skills/{name}/activate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillActivateBody {
    pub cwd: Option<String>,
    #[serde(default)]
    pub args: String,
}

/// Rendered activation (the durable `skill_activated` record plus its block).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillActivation {
    pub activation: Value,
    pub text: String,
}

/// One builtin tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToolView {
    pub name: String,
    pub description: String,
    pub parameters: Value,
    pub read_only: bool,
    pub destructive: bool,
    pub concurrent_safe: bool,
    pub source: String,
}

/// `GET /api/v1/tools`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToolsResponse {
    pub tools: Vec<ToolView>,
}
