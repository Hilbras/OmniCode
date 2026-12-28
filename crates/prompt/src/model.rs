//! Prompt input and assembled output types.

use std::path::PathBuf;

use crate::environment;

/// Everything the prompt builder needs for one render. Values are supplied by
/// the host (SDK/daemon) so the crate stays pure and testable.
#[derive(Debug, Clone)]
pub struct PromptInput {
    pub cwd: PathBuf,
    pub home: PathBuf,
    /// Product name the agent calls itself (`[identity].name`).
    pub product_name: String,
    /// User-Agent product token / MCP client name (`[identity].slug`).
    pub product_slug: String,
    pub model: String,
    pub os: String,
    pub shell: String,
    pub now_ms: u64,
    pub skills_listing: Option<String>,
    pub plugin_sections: Option<String>,
    /// Pre-rendered project AGENTS.md section (None → discover from `cwd`).
    pub agents_md_override: Option<String>,
    pub memory_guidance: Option<String>,
    pub additional_dirs: Vec<String>,
    pub reply_style_guide: String,
    pub notify_user_guidance: String,
    pub role_additional: String,
}

impl PromptInput {
    /// Minimal input for `cwd`/`home`; callers override the fields they know.
    pub fn new(cwd: impl Into<PathBuf>, home: impl Into<PathBuf>) -> Self {
        Self {
            cwd: cwd.into(),
            home: home.into(),
            product_name: "OmniCode".to_string(),
            product_slug: "omnicode".to_string(),
            model: String::new(),
            os: environment::os_name().to_string(),
            shell: environment::detect_shell(),
            now_ms: now_ms(),
            skills_listing: None,
            plugin_sections: None,
            agents_md_override: None,
            memory_guidance: None,
            additional_dirs: Vec::new(),
            reply_style_guide: String::new(),
            notify_user_guidance: String::new(),
            role_additional: String::new(),
        }
    }
}

/// Current wall clock in milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Rendered system prompt plus a stable hash of its cacheable prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemPrompt {
    pub system: String,
    pub cache_prefix_hash: String,
}

impl SystemPrompt {
    /// Wrap text and hash it (blake3 hex).
    pub fn new(system: impl Into<String>) -> Self {
        let system = system.into();
        let cache_prefix_hash = crate::assemble::hash_text(&system);
        Self {
            system,
            cache_prefix_hash,
        }
    }

    /// Append a dynamic tail (e.g. the plan-mode reminder) after the cacheable
    /// prefix and recompute the hash.
    pub fn with_appended(mut self, tail: &str) -> Self {
        let tail = tail.trim();
        if !tail.is_empty() {
            if !self.system.is_empty() {
                self.system.push_str("\n\n");
            }
            self.system.push_str(tail);
            self.cache_prefix_hash = crate::assemble::hash_text(&self.system);
        }
        self
    }
}
