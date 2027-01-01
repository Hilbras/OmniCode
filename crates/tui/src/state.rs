//! App state: loaded from `~/.omnicode/config.toml` + `mcp.json`, persisted on change.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use omnicode_config::{Config, PermissionMode, ProviderEntry, read_file, write_file};
use omnicode_sdk::SessionStore;
use omnicode_sdk::mcp::config::{ServerConfig, parse_servers};

use crate::catalog::builtin_models;
pub use crate::labels::{permission_copy, pretty_model};

/// One selectable model.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelChoice {
    pub alias: String,
    pub name: String,
    pub provider: String,
    pub efforts: Vec<String>,
}

/// One provider row in `/providers`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderRow {
    pub id: String,
    pub label: String,
    pub base_url: String,
    pub configured: bool,
    pub models: Vec<String>,
    /// True when the active model's provider is in this row (`← current`).
    pub has_active: bool,
    /// Registry source URL when imported from a custom registry `api.json`.
    pub source_url: Option<String>,
    /// All provider ids grouped under this row.
    pub provider_ids: Vec<String>,
}

/// One MCP server row in `/mcp`.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerRow {
    pub name: String,
    pub transport: String,
    pub target: String,
    pub enabled: bool,
    pub status: String,
    /// Auth summary (empty for stdio/static, or OAuth token state).
    pub auth: String,
}

/// One skill row in `/skills`.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillRow {
    pub name: String,
    pub description: String,
    pub source: String,
    pub trust: String,
}

/// One discovered subagent profile row in `/subagents`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentRow {
    pub name: String,
    pub description: String,
    pub scope: String,
    pub when_to_use: Option<String>,
}

/// Mutable TUI state shared by the app and its pages.
pub struct AppState {
    pub home: PathBuf,
    pub work_dir: PathBuf,
    pub version: String,
    pub session_id: Option<String>,
    pub config: Config,
    pub model_alias: String,
    pub thinking_effort: String,
    pub permission_mode: PermissionMode,
    pub theme: String,
    pub trusted: bool,
    pub servers: BTreeMap<String, ServerConfig>,
    /// Latest prompt tokens reported by the model (context in use).
    pub context_tokens: u64,
    /// Model context window when known (0 = unknown).
    pub max_context_tokens: u64,
    /// Fallback percentage when no window is known.
    pub context_usage_pct: u64,
    /// Plan mode: read-only planning; writes are denied until it is off.
    pub plan_mode: bool,
    /// Shell input mode (`!` prompt): the editor submits a bash command.
    pub shell_mode: bool,
    /// Swarm mode (old `/swarm`): footer badge + swarm task activation.
    pub swarm_mode: bool,
    /// Tower mode (old `/tower`): footer badge + base branch.
    pub tower_mode: bool,
    pub tower_base: Option<String>,
    /// Current autonomous goal (old `AppState.goal`; projected from durable
    /// `goal_set` / `goal_updated` events).
    pub goal: Option<omnicode_sdk::tools::goal::GoalState>,
    /// Main-agent profile selected at launch (`--agent` / `--agent-file`).
    pub agent_profile: Option<String>,
    pub agent_file: Option<PathBuf>,
    /// Explicit skill directories from `--skills-dir` (replaces user/project roots).
    pub skills_dirs: Vec<PathBuf>,
    /// Extra workspace roots from `--add-dir` (merged into the path policy).
    pub additional_dirs: Vec<PathBuf>,
}

impl AppState {
    pub fn load(home: PathBuf, work_dir: PathBuf) -> Self {
        let config = read_file(&home.join("config.toml"))
            .ok()
            .flatten()
            .unwrap_or_default();
        let model_alias = if config.model.model.is_empty() {
            String::new()
        } else {
            config.model.model.clone()
        };
        let permission_mode = config.permissions.mode;
        let plan_mode = config.permissions.default_plan_mode;
        let thinking_effort = config.model.effort.clone();
        let servers = load_servers(&home.join("mcp.json"));
        let mut config_window = config.model.context_window;
        if config_window == 0 && !model_alias.is_empty() {
            config_window = omnicode_sdk::context_lengths::resolve_for_alias(&home, &model_alias)
                .map(|resolved| resolved.tokens)
                .unwrap_or(0);
        }
        let trusted = crate::trust_store::is_trusted(&home, &work_dir);
        Self {
            home,
            work_dir,
            version: env!("CARGO_PKG_VERSION").to_string(),
            session_id: None,
            config,
            model_alias,
            thinking_effort,
            permission_mode,
            theme: "dark".into(),
            trusted,
            servers,
            context_tokens: 0,
            max_context_tokens: config_window,
            context_usage_pct: 0,
            plan_mode,
            shell_mode: false,
            swarm_mode: false,
            tower_mode: false,
            tower_base: None,
            goal: None,
            agent_profile: None,
            agent_file: None,
            skills_dirs: Vec::new(),
            additional_dirs: Vec::new(),
        }
    }

    /// Re-resolve the context window for the current model from the cached
    /// models.dev limits when the config does not declare one.
    pub fn refresh_context_window(&mut self) {
        if self.config.model.context_window > 0 {
            self.max_context_tokens = self.config.model.context_window;
            return;
        }
        let window =
            omnicode_sdk::context_lengths::resolve_for_alias(&self.home, &self.model_alias)
                .map(|resolved| resolved.tokens)
                .unwrap_or(0);
        self.max_context_tokens = window;
    }

    /// Persist model + permission settings back to `config.toml`.
    pub fn save_config(&mut self) {
        self.config.model.model = self.model_alias.clone();
        if let Some((provider, _)) = self.model_alias.split_once('/')
            && !provider.is_empty()
        {
            self.config.model.provider = provider.to_string();
        }
        self.config.model.effort = self.thinking_effort.clone();
        self.config.permissions.mode = self.permission_mode;
        let _ = write_file(&self.home.join("config.toml"), &self.config);
    }

    /// Save MCP server map to `mcp.json`.
    pub fn save_servers(&self) {
        let _ = save_servers(&self.home.join("mcp.json"), &self.servers);
    }

    /// All models from configured providers + builtin defaults.
    pub fn models(&self) -> Vec<ModelChoice> {
        let mut out = Vec::new();
        for (id, entry) in &self.config.providers {
            for m in &entry.models {
                out.push(ModelChoice {
                    alias: format!("{id}/{m}"),
                    name: pretty_model(m),
                    provider: id.clone(),
                    efforts: Vec::new(),
                });
            }
        }
        if out.is_empty() {
            // Builtin defaults keep the picker useful before /provider is used.
            for (provider, model, efforts) in builtin_models() {
                out.push(ModelChoice {
                    alias: format!("{provider}/{model}"),
                    name: pretty_model(model),
                    provider: provider.to_string(),
                    efforts: efforts.iter().map(|s| s.to_string()).collect(),
                });
            }
        }
        out
    }

    /// Providers for the `/providers` manager: configured ones first, with
    /// builtin labels and registry-source grouping (old manager rows).
    pub fn provider_rows(&self) -> Vec<ProviderRow> {
        let active_provider =
            crate::provider_runtime::split_alias(&self.model_alias, &self.config).0;
        let mut out: Vec<ProviderRow> = Vec::new();
        for (id, entry) in &self.config.providers {
            let label = match &entry.source_url {
                Some(url) => registry_label(url),
                None => crate::catalog::builtin_provider(id)
                    .map(|p| p.label.to_string())
                    .unwrap_or_else(|| id.clone()),
            };
            // Registry-imported providers from the same URL group into one row
            // (old manager behaviour): the row exposes the first provider id
            // but lists every provider in it for edit/delete.
            let group = entry.source_url.clone();
            if let Some(src) = &group
                && let Some(row) = out
                    .iter_mut()
                    .find(|r| r.source_url.as_deref() == Some(src.as_str()))
            {
                row.models.extend(entry.models.clone());
                if row.id == active_provider {
                    row.has_active = true;
                }
                continue;
            }
            out.push(ProviderRow {
                id: id.clone(),
                label,
                base_url: entry.base_url.clone(),
                configured: true,
                models: entry.models.clone(),
                has_active: *id == active_provider,
                source_url: group,
                provider_ids: vec![id.clone()],
            });
        }
        // Fill provider_ids for grouped registry rows.
        for row in &mut out {
            if let Some(src) = &row.source_url {
                row.provider_ids = self
                    .config
                    .providers
                    .iter()
                    .filter(|(_, e)| e.source_url.as_deref() == Some(src.as_str()))
                    .map(|(id, _)| id.clone())
                    .collect();
            }
        }
        out
    }

    /// Server rows with status derived from `enabled`.
    pub fn server_rows(&self) -> Vec<ServerRow> {
        self.servers
            .iter()
            .map(|(name, cfg)| {
                let (transport, target) = match cfg {
                    ServerConfig::Stdio(s) => (
                        "stdio".to_string(),
                        format!("{} {}", s.command, s.args.join(" "))
                            .trim()
                            .to_string(),
                    ),
                    ServerConfig::Http(r) => ("http".to_string(), r.url.clone()),
                    ServerConfig::Sse(r) => ("sse".to_string(), r.url.clone()),
                };
                let auth = crate::mcp_auth::auth_summary(&self.home, cfg);
                ServerRow {
                    name: name.clone(),
                    transport,
                    target,
                    enabled: cfg.enabled(),
                    status: if cfg.enabled() {
                        "configured".into()
                    } else {
                        "disabled".into()
                    },
                    auth,
                }
            })
            .collect()
    }

    /// Discover subagent profiles for `/subagents`.
    pub fn subagent_rows(&self) -> Vec<SubagentRow> {
        crate::subagent_rows::subagent_rows(&self.home, &self.work_dir, &self.config)
    }

    /// Discover skills for the workspace.
    pub fn skill_rows(&self) -> Vec<SkillRow> {
        let roots = omnicode_sdk::plugins_runtime::skill_roots(
            &self.home,
            &self.work_dir,
            &[],
            self.trusted,
            &self.config,
        );
        match omnicode_sdk::skills::discover(&roots) {
            Ok(found) => {
                let skills = omnicode_sdk::policy_gate::filter_skills(&self.config, found.skills);
                let cat = omnicode_sdk::skills::Catalog::new(skills);
                cat.list()
                    .iter()
                    .map(|s| SkillRow {
                        name: s.name.clone(),
                        description: s.description.clone(),
                        source: format!("{:?}", s.source).to_lowercase(),
                        trust: match s.trust {
                            omnicode_sdk::skills::Trust::Trusted => "trusted".into(),
                            omnicode_sdk::skills::Trust::Untrusted => "untrusted".into(),
                        },
                    })
                    .collect()
            }
            Err(_) => Vec::new(),
        }
    }

    /// Open the session store.
    pub fn store(&self) -> Option<SessionStore> {
        SessionStore::open(&self.home).ok()
    }

    pub fn add_provider(&mut self, id: &str, entry: ProviderEntry) {
        self.config.providers.insert(id.to_string(), entry);
        self.save_config();
    }

    pub fn remove_provider(&mut self, id: &str) {
        self.config.providers.remove(id);
        self.save_config();
    }
}

/// `host[:port] + pathname` label for a registry URL (old `sourceUrlLabel`,
/// where `URL.host` keeps a non-default port).
fn registry_label(url: &str) -> String {
    match omnicode_egress::Url::parse(url) {
        Ok(u) => {
            let path = u.path().trim_end_matches('/');
            let host = match (u.host_str(), u.port()) {
                (Some(h), Some(p)) => format!("{h}:{p}"),
                (Some(h), None) => h.to_string(),
                _ => url.to_string(),
            };
            format!("{host}{path}")
        }
        Err(_) => url.to_string(),
    }
}

fn load_servers(path: &Path) -> BTreeMap<String, ServerConfig> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return BTreeMap::new();
    };
    parse_servers(&value).unwrap_or_default()
}

fn save_servers(path: &Path, servers: &BTreeMap<String, ServerConfig>) -> Result<(), String> {
    let mut map = serde_json::Map::new();
    for (name, cfg) in servers {
        map.insert(name.clone(), cfg.to_json());
    }
    let doc = serde_json::json!({ "mcpServers": map });
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(
        path,
        serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
