//! Configuration model: layered TOML (global → project → managed), with a
//! managed-policy tier that user/project layers cannot override.
//!
//! M0 ships the shape and merge logic; features add their own sections later.

use std::collections::BTreeMap;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub mod agents;
pub use agents::{AgentsSection, EXTRA_AGENT_DIRS_ENV};
pub mod automation;
pub use automation::{AutomationSection, DEFAULT_MAX_PARALLEL_JOBS, ResolvedAutomationConfig};
pub mod auxiliary;
pub use auxiliary::{AuxFallbackEntry, AuxiliarySection, AuxiliaryTaskConfig};
pub mod background;
pub use background::{BackgroundSection, PrintBackgroundMode, ResolvedBackgroundConfig};
pub mod budgets;
pub use budgets::{
    BudgetLimits, BudgetLimitsSection, BudgetPricingSection, BudgetsSection, ModelPricing,
    ResolvedBudgetsConfig,
};
pub mod cron;
pub mod daemon;
pub use daemon::{
    DEFAULT_DAEMON_HOST, DEFAULT_DAEMON_PORT, DEFAULT_MAX_BODY_BYTES, DEFAULT_RATE_LIMIT_BURST,
    DEFAULT_RATE_LIMIT_PER_SECOND, DaemonSection,
};
pub mod env_model;
pub use cron::{CronSection, ResolvedCronConfig};
pub use env_model::{EnvModel, apply_env_model, env_model_configured, env_model_from_env};
pub mod experimental;
pub use experimental::{EXPERIMENTAL_MEMORY_ENV, ExperimentalSection};
pub mod memory;
pub mod plugins;
pub use memory::{
    DEFAULT_MAX_CONTENT_CHARS, MEMORY_DIR_ENV, MEMORY_ENABLED_ENV, MEMORY_MAX_CONTENT_CHARS_ENV,
    MemorySection, ResolvedMemoryConfig,
};
pub use plugins::PluginsSection;
pub mod compaction;
pub mod hooks;
pub mod image;
pub use compaction::{
    COMPACTION_AUTO_ENV, COMPACTION_CLEAR_TOOL_RESULTS_ENV, COMPACTION_HYGIENE_RATIO_ENV,
    COMPACTION_KEEP_TOKENS_ENV, COMPACTION_MODEL_ENV, COMPACTION_TOOL_OUTPUT_MAX_CHARS_ENV,
    COMPACTION_TRIGGER_RATIO_ENV, CompactionSection, DEFAULT_HYGIENE_RATIO, DEFAULT_MIN_CONTEXT,
    DEFAULT_OVERFLOW_COOLDOWN_SECS, DEFAULT_PROTECT_FIRST, DEFAULT_PROTECT_LAST,
    DEFAULT_TRIGGER_RATIO, ResolvedCompactionConfig,
};
pub use hooks::{HookConfig, HookEventName, HooksSection};
pub use image::{
    DEFAULT_MAX_EDGE_PX as DEFAULT_IMAGE_MAX_EDGE_PX, DEFAULT_READ_BYTE_BUDGET,
    IMAGE_MAX_EDGE_PX_ENV, IMAGE_READ_BYTE_BUDGET_ENV, ImageSection, ResolvedImageConfig,
};
pub mod identity;
pub mod layered;
pub use identity::{
    DEFAULT_NAME, IDENTITY_NAME_ENV, IDENTITY_SLUG_ENV, IdentitySection, ResolvedIdentity,
};
pub mod loop_control;
pub mod merge;
pub mod models;
pub use loop_control::{LoopControlSection, ResolvedLoopControl};
pub use merge::merge;
pub use models::ModelOverrideSection;
pub mod policy;
pub use policy::{PolicyAction, PolicyEffect, PolicySection, PolicyStatement};
pub mod sandbox;
pub mod secondary_model;
pub mod subagent;
pub mod swarm;
pub mod workspace;
pub use sandbox::{
    ResolvedSandboxConfig, SANDBOX_BACKEND_ENV, SANDBOX_MODE_ENV, SANDBOX_NETWORK_ENV,
    SANDBOX_WRITE_ROOTS_ENV, SandboxSection,
};
pub use secondary_model::{SecondaryModelEntry, SecondaryModelSection};
use subagent::SubagentSection;
use swarm::SwarmSection;
pub use workspace::{
    WorkspaceSection, local_config_path, read_local_workspace, write_local_workspace,
};

/// Top-level configuration document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    pub model: ModelSection,
    pub identity: IdentitySection,
    pub permissions: PermissionsSection,
    pub sandbox: SandboxSection,
    pub compaction: CompactionSection,
    pub auxiliary: AuxiliarySection,
    pub loop_control: LoopControlSection,
    pub providers: BTreeMap<String, ProviderEntry>,
    /// Per-model alias overrides (`[models.<alias>]`), keyed by
    /// `provider/model` or a bare model id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub models: BTreeMap<String, ModelOverrideSection>,
    pub agents: AgentsSection,
    pub background: BackgroundSection,
    pub cron: CronSection,
    pub automation: AutomationSection,
    pub memory: MemorySection,
    pub experimental: ExperimentalSection,
    pub secondary_model: SecondaryModelSection,
    pub subagent: SubagentSection,
    pub swarm: SwarmSection,
    pub hooks: HooksSection,
    pub plugins: PluginsSection,
    pub policy: PolicySection,
    pub workspace: WorkspaceSection,
    #[serde(default, skip_serializing_if = "DaemonSection::is_default")]
    pub daemon: DaemonSection,
    #[serde(default, skip_serializing_if = "ImageSection::is_empty")]
    pub image: ImageSection,
    #[serde(default, skip_serializing_if = "BudgetsSection::is_empty")]
    pub budgets: BudgetsSection,
    /// Legacy provider allow-list (migrated into `provider.use` statements).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled_providers: Option<Vec<String>>,
    /// Legacy provider deny-list (migrated into `provider.use` statements).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled_providers: Option<Vec<String>>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            model: ModelSection::default(),
            identity: IdentitySection::default(),
            permissions: PermissionsSection::default(),
            sandbox: SandboxSection::default(),
            compaction: CompactionSection::default(),
            auxiliary: AuxiliarySection::default(),
            loop_control: LoopControlSection::default(),
            providers: BTreeMap::new(),
            models: BTreeMap::new(),
            agents: AgentsSection::default(),
            background: BackgroundSection::default(),
            cron: CronSection::default(),
            automation: AutomationSection::default(),
            memory: MemorySection::default(),
            experimental: ExperimentalSection::default(),
            secondary_model: SecondaryModelSection::default(),
            subagent: SubagentSection::default(),
            swarm: SwarmSection::default(),
            hooks: HooksSection::default(),
            plugins: PluginsSection::default(),
            policy: PolicySection::default(),
            workspace: WorkspaceSection::default(),
            daemon: DaemonSection::default(),
            image: ImageSection::default(),
            budgets: BudgetsSection::default(),
            enabled_providers: None,
            disabled_providers: None,
        }
    }
}

/// One configured provider (builtin vendor or custom endpoint).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ProviderEntry {
    /// Vendor/base URL (e.g. `https://api.anthropic.com`).
    pub base_url: String,
    /// Auth scheme: `api_key` | `bearer` | `custom_header` | `none`.
    pub auth: String,
    /// Optional custom header name when `auth = "custom_header"`.
    pub header: Option<String>,
    /// Identifier of an environment variable holding the API key.
    pub api_key_env: Option<String>,
    /// Additional environment variables for an ordered key pool (each value
    /// may also be a comma/newline separated list). Tried after `api_key_env`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub api_key_envs: Vec<String>,
    /// Models known for this provider (alias → model id is the key).
    pub models: Vec<String>,
    /// Optional explicit wire protocol (`openai-chat`, `openai-responses`,
    /// `anthropic`, `google-genai`); inferred from the provider/base URL when absent.
    pub wire: Option<String>,
    /// Allow loopback/private targets and plain http (local model servers).
    pub allow_private_network: bool,
    /// Registry URL this provider was imported from (groups registry rows).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    /// Extra HTTP headers attached to provider requests (lowest precedence;
    /// auth headers still win).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_headers: BTreeMap<String, String>,
}

impl Default for ProviderEntry {
    fn default() -> Self {
        Self {
            base_url: String::new(),
            auth: "api_key".into(),
            header: None,
            api_key_env: None,
            api_key_envs: Vec::new(),
            models: Vec::new(),
            wire: None,
            allow_private_network: false,
            source_url: None,
            custom_headers: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ModelSection {
    /// Default provider id, e.g. `anthropic`, `openai`.
    pub provider: String,
    /// Default model id (empty = provider default).
    pub model: String,
    /// Reasoning effort: low | medium | high.
    pub effort: String,
    /// Context window in tokens for the selected model (0 = unknown). When
    /// set, the footer reports `context: N% (used/window)` instead of a raw
    /// token count.
    #[serde(skip_serializing_if = "is_zero")]
    pub context_window: u64,
}

impl Default for ModelSection {
    fn default() -> Self {
        Self {
            provider: "anthropic".into(),
            model: String::new(),
            effort: "medium".into(),
            context_window: 0,
        }
    }
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// Permission mode. `manual` asks for everything risky, `auto` asks when
/// needed, `yolo` never asks (hard denies still apply).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PermissionMode {
    Manual,
    Auto,
    Yolo,
}

impl std::fmt::Display for PermissionMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            PermissionMode::Manual => "manual",
            PermissionMode::Auto => "auto",
            PermissionMode::Yolo => "yolo",
        })
    }
}

impl PermissionMode {
    /// Parse a permission mode name (`manual` | `auto` | `yolo`).
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "manual" => Some(PermissionMode::Manual),
            "auto" => Some(PermissionMode::Auto),
            "yolo" => Some(PermissionMode::Yolo),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PermissionsSection {
    pub mode: PermissionMode,
    /// Start new sessions in plan mode (read-only planning; old
    /// `defaultPlanMode`).
    #[serde(default)]
    pub default_plan_mode: bool,
    /// Patterns never allowed regardless of mode or approvals.
    pub hard_deny: Vec<String>,
    /// Dangerous-command guard (old `permissions.dangerousCommandGuard`,
    /// default true; `OMNICODE_DANGEROUS_COMMAND_GUARD=false` disables).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dangerous_command_guard: Option<bool>,
    /// Path to the exec-policy JSON file (old `[execPolicy] path`). Relative
    /// paths resolve against the Omnicode home, never the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exec_policy: Option<String>,
}

impl Default for PermissionsSection {
    fn default() -> Self {
        Self {
            mode: PermissionMode::Auto,
            default_plan_mode: false,
            hard_deny: vec![
                "~/.ssh/**".into(),
                "~/.aws/**".into(),
                "~/.gnupg/**".into(),
                "**/.env".into(),
                "**/.env.*".into(),
            ],
            dangerous_command_guard: None,
            exec_policy: None,
        }
    }
}

/// Source layer of a config document. Policy statements rank
/// repository/project < user/global < organization < managed; `Org` carries
/// policy statements only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Global,
    Project,
    Org,
    Managed,
}

/// Parse one TOML string into a Config (migrating legacy provider lists into
/// `[policy]` statements).
pub fn parse_toml(input: &str) -> Result<Config, ConfigError> {
    let mut config: Config =
        toml::from_str(input).map_err(|e| ConfigError::Parse(e.to_string()))?;
    config.migrate_legacy_policy();
    Ok(config)
}

/// Read a config file; missing file yields `None`.
pub fn read_file(path: &Path) -> Result<Option<Config>, ConfigError> {
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(path).map_err(|e| ConfigError::Io(e.to_string()))?;
    parse_toml(&text).map(Some)
}

/// Write a config document as TOML, creating parent directories.
pub fn write_file(path: &Path, cfg: &Config) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| ConfigError::Io(e.to_string()))?;
    }
    let text = toml::to_string_pretty(cfg).map_err(|e| ConfigError::Parse(e.to_string()))?;
    std::fs::write(path, text).map_err(|e| ConfigError::Io(e.to_string()))
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("io: {0}")]
    Io(String),
    #[error("config parse: {0}")]
    Parse(String),
}
