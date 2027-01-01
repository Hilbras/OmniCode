//! Harness: the SDK entry point over the session store.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::errors::{SdkError, SdkResult};
use crate::session::SessionHandle;
use omnicode_protocol::SessionMeta;
use omnicode_session::SessionStore;

/// Harness construction options.
#[derive(Clone)]
pub struct HarnessOptions {
    pub home: PathBuf,
    /// Working directory for the agent loop (defaults to process cwd).
    pub cwd: PathBuf,
    /// Optional skills catalog dirs to expose.
    pub skills_enabled: bool,
    /// Start turns in plan mode (read-only planning; old `planMode`).
    pub plan_mode: bool,
    /// Workspace trust: project skills are discovered only when true
    /// (old `WorkspaceTrust` gating project integrations).
    pub trusted: bool,
    /// Host web-search implementation (None => WebSearch is not listed).
    pub web_search: Option<Arc<dyn omnicode_tools::WebSearchPort>>,
    /// Host URL-fetch implementation (None => FetchURL is not listed).
    pub fetch_url: Option<Arc<dyn omnicode_tools::FetchUrlPort>>,
    /// Optional host LSP port override (None => per-session stdio pool).
    pub lsp_port: Option<Arc<dyn omnicode_tools::LspPort>>,
    /// Print mode (`omnicode prompt` / `-p`): background defaults differ (no timeouts).
    pub print_mode: bool,
    /// Explicit skill directories (`--skills-dir`): when non-empty these replace
    /// the user + project skill roots for this process.
    pub skills_dirs: Vec<PathBuf>,
    /// Extra workspace roots (`--add-dir`): merged into the path policy for this
    /// process without writing `.omnicode/local.toml`.
    pub additional_dirs: Vec<PathBuf>,
}

impl std::fmt::Debug for HarnessOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HarnessOptions")
            .field("home", &self.home)
            .field("cwd", &self.cwd)
            .field("skills_enabled", &self.skills_enabled)
            .field("plan_mode", &self.plan_mode)
            .field("trusted", &self.trusted)
            .field("web_search", &self.web_search.is_some())
            .field("fetch_url", &self.fetch_url.is_some())
            .field("lsp_port", &self.lsp_port.is_some())
            .field("print_mode", &self.print_mode)
            .field("skills_dirs", &self.skills_dirs)
            .field("additional_dirs", &self.additional_dirs)
            .finish()
    }
}

impl HarnessOptions {
    pub fn new(home: impl Into<PathBuf>) -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self {
            home: home.into(),
            cwd,
            skills_enabled: true,
            plan_mode: false,
            trusted: true,
            web_search: None,
            fetch_url: None,
            lsp_port: None,
            print_mode: false,
            skills_dirs: Vec::new(),
            additional_dirs: Vec::new(),
        }
    }

    /// Override the working directory used by the agent loop and tools.
    pub fn with_cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = cwd.into();
        self
    }

    /// Mark this harness as print-mode (background default timeouts disabled).
    pub fn with_print_mode(mut self, print_mode: bool) -> Self {
        self.print_mode = print_mode;
        self
    }

    /// Start turns in plan mode (read-only planning).
    pub fn with_plan_mode(mut self, plan_mode: bool) -> Self {
        self.plan_mode = plan_mode;
        self
    }

    /// Whether the workspace is trusted (gates project skill discovery).
    pub fn with_trusted(mut self, trusted: bool) -> Self {
        self.trusted = trusted;
        self
    }

    /// Inject a host web-search provider (enables the WebSearch tool).
    pub fn with_web_search(mut self, port: Arc<dyn omnicode_tools::WebSearchPort>) -> Self {
        self.web_search = Some(port);
        self
    }

    /// Inject a host URL-fetch provider (enables the FetchURL tool).
    pub fn with_fetch_url(mut self, port: Arc<dyn omnicode_tools::FetchUrlPort>) -> Self {
        self.fetch_url = Some(port);
        self
    }

    /// Inject a host LSP port (overrides the default per-session stdio pool).
    pub fn with_lsp_port(mut self, port: Arc<dyn omnicode_tools::LspPort>) -> Self {
        self.lsp_port = Some(port);
        self
    }

    /// Replace the user/project skill roots with explicit directories
    /// (`--skills-dir`).
    pub fn with_skills_dirs(mut self, dirs: Vec<PathBuf>) -> Self {
        self.skills_dirs = dirs;
        self
    }

    /// Add extra workspace roots for this process (`--add-dir`).
    pub fn with_additional_dirs(mut self, dirs: Vec<PathBuf>) -> Self {
        self.additional_dirs = dirs;
        self
    }
}

/// A live OmniCode host: sessions, tools catalog, skills catalog.
pub struct Harness {
    pub(crate) store: Arc<Mutex<SessionStore>>,
    options: HarnessOptions,
}

impl Harness {
    /// Open (creating if needed) the store at `home`.
    pub fn open(home: impl Into<PathBuf>) -> SdkResult<Self> {
        Self::with_options(HarnessOptions::new(home))
    }

    pub fn with_options(options: HarnessOptions) -> SdkResult<Self> {
        // Validate `OMNICODE_MODEL_*` at startup (missing API key, bad ints,
        // unknown provider type fail before any turn runs).
        omnicode_config::env_model_from_env()
            .map_err(|error| SdkError::config(error.to_string()))?;
        let store = SessionStore::open(&options.home).map_err(SdkError::from)?;
        Ok(Self {
            store: Arc::new(Mutex::new(store)),
            options,
        })
    }

    pub fn home(&self) -> &std::path::Path {
        self.options.home.as_path()
    }

    fn options_for_meta(&self, meta: &SessionMeta) -> HarnessOptions {
        let mut options = self.options.clone();
        if !meta.work_dir.trim().is_empty() {
            options.cwd = PathBuf::from(&meta.work_dir);
        }
        options
    }

    /// Create a session and return a handle to it.
    pub fn create_session(&self, title: &str) -> SdkResult<SessionHandle> {
        self.create_session_in(title, "")
    }

    /// Create a session bound to a workspace directory (fires `SessionStart`
    /// with source `startup` when `[[hooks]]` are configured).
    pub fn create_session_in(&self, title: &str, work_dir: &str) -> SdkResult<SessionHandle> {
        let meta = self
            .store
            .lock()
            .map_err(|e| SdkError::internal(e.to_string()))?
            .create_in(title, work_dir)
            .map_err(SdkError::from)?;
        let options = self.options_for_meta(&meta);
        let handle = SessionHandle::new(self.store.clone(), meta.clone(), options);
        if let Ok(Some(config)) = omnicode_config::layered::read_layered(&self.options.home) {
            let cwd = if work_dir.is_empty() {
                self.options.cwd.as_path()
            } else {
                std::path::Path::new(work_dir)
            };
            crate::hooks_runtime::session_start_for(
                Some(&handle),
                &config,
                cwd,
                &meta.id,
                &meta.title,
                "startup",
            );
        }
        Ok(handle)
    }

    /// Delete a session (its directory + index rows; fires `SessionEnd`
    /// reason `archive` when the session exists).
    pub fn delete_session(&self, id: &str) -> SdkResult<()> {
        if let Ok(handle) = self.get_session(id)
            && let Ok(Some(config)) = omnicode_config::layered::read_layered(&self.options.home)
        {
            crate::hooks_runtime::session_end(&handle, &config, &self.options.cwd, "archive");
        }
        self.store
            .lock()
            .map_err(|e| SdkError::internal(e.to_string()))?
            .delete(id)
            .map_err(SdkError::from)
    }

    /// Open an existing session (fires `SessionStart` source `resume` when
    /// `[[hooks]]` are configured).
    pub fn get_session(&self, id: &str) -> SdkResult<SessionHandle> {
        let meta = self
            .store
            .lock()
            .map_err(|e| SdkError::internal(e.to_string()))?
            .open_session(id)
            .map_err(SdkError::from)?;
        let options = self.options_for_meta(&meta);
        let handle = SessionHandle::new(self.store.clone(), meta.clone(), options);
        if let Ok(Some(config)) = omnicode_config::layered::read_layered(&self.options.home) {
            crate::hooks_runtime::session_start_for(
                Some(&handle),
                &config,
                &self.options.cwd,
                &meta.id,
                &meta.title,
                "resume",
            );
        }
        Ok(handle)
    }

    /// List sessions (most recent first).
    pub fn list_sessions(&self) -> SdkResult<Vec<SessionMeta>> {
        self.store
            .lock()
            .map_err(|e| SdkError::internal(e.to_string()))?
            .list()
            .map_err(SdkError::from)
    }

    /// Fork an existing session.
    pub fn fork_session(&self, id: &str, at_seq: Option<u64>) -> SdkResult<SessionHandle> {
        let meta = self
            .store
            .lock()
            .map_err(|e| SdkError::internal(e.to_string()))?
            .fork(id, at_seq)
            .map_err(SdkError::from)?;
        let options = self.options_for_meta(&meta);
        Ok(SessionHandle::new(self.store.clone(), meta, options))
    }

    /// Export a session as a JSON document.
    pub fn export_session(&self, id: &str) -> SdkResult<Value> {
        self.store
            .lock()
            .map_err(|e| SdkError::internal(e.to_string()))?
            .export(id)
            .map_err(SdkError::from)
    }

    /// Import a session from an exported document.
    pub fn import_session(&self, doc: &Value) -> SdkResult<SessionMeta> {
        self.store
            .lock()
            .map_err(|e| SdkError::internal(e.to_string()))?
            .import(doc)
            .map_err(SdkError::from)
    }

    /// Export a session, optionally including file-history records and blobs.
    pub fn export_session_with_history(&self, id: &str, include_history: bool) -> SdkResult<Value> {
        self.store
            .lock()
            .map_err(|e| SdkError::internal(e.to_string()))?
            .export_with_history(id, include_history)
            .map_err(SdkError::from)
    }

    /// Names of builtin tools (static catalog; M1 adds a live registry).
    pub fn tools_catalog(&self) -> Vec<Value> {
        let registry = omnicode_tools::builtins::registry();
        registry
            .list()
            .iter()
            .map(|e| {
                json!({
                    "name": e.meta.name,
                    "description": e.meta.description,
                    "read_only": e.meta.read_only,
                    "destructive": e.meta.destructive,
                })
            })
            .collect()
    }

    /// Discover skills for `cwd` (user + project roots).
    pub fn skills_catalog(&self, cwd: &std::path::Path) -> SdkResult<omnicode_skills::Catalog> {
        let config = omnicode_config::layered::read_layered(&self.options.home)
            .ok()
            .flatten()
            .unwrap_or_default();
        let roots = crate::plugins_runtime::skill_roots_with_dirs(
            &self.options.home,
            cwd,
            &[],
            self.options.trusted,
            &config,
            &self.options.skills_dirs,
        );
        let found =
            omnicode_skills::discover(&roots).map_err(|e| SdkError::runtime(e.to_string()))?;
        let skills = crate::policy_gate::filter_skills(&config, found.skills);
        Ok(omnicode_skills::Catalog::new(skills))
    }
}
