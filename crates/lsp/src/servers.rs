//! Built-in language server defaults and language-id mapping.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_REQUEST_TIMEOUT_MS: u64 = 15_000;
pub const DEFAULT_INITIALIZE_TIMEOUT_MS: u64 = 10_000;
pub const DEFAULT_DIAGNOSTICS_TIMEOUT_MS: u64 = 1_500;
pub const MIN_TIMEOUT_MS: u64 = 100;
pub const MAX_TIMEOUT_MS: u64 = 60_000;
/// Maximum items rendered for list-like operations (diagnostics, locations, symbols).
pub const MAX_RESULTS: usize = 200;

/// One language server configuration (defaults or `.omnicode/lsp.toml` override).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerConfig {
    /// Stable server id (`rust`, `typescript`, `python`, or a custom key).
    pub id: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub root_markers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initialization_options: Option<Value>,
    #[serde(default)]
    pub disabled: bool,
    /// Optional extension → LSP languageId map overrides.
    #[serde(default)]
    pub language_ids: BTreeMap<String, String>,
}

impl ServerConfig {
    pub fn new(
        id: &str,
        command: &str,
        args: &[&str],
        extensions: &[&str],
        markers: &[&str],
    ) -> Self {
        Self {
            id: id.to_string(),
            command: command.to_string(),
            args: args.iter().map(|s| (*s).to_string()).collect(),
            env: BTreeMap::new(),
            extensions: extensions.iter().map(|s| (*s).to_string()).collect(),
            root_markers: markers.iter().map(|s| (*s).to_string()).collect(),
            initialization_options: None,
            disabled: false,
            language_ids: BTreeMap::new(),
        }
    }

    /// Language id for `extension` using overrides, defaults, or the extension itself.
    pub fn language_id(&self, extension: &str) -> String {
        let ext = extension.to_ascii_lowercase();
        if let Some(id) = self.language_ids.get(&ext)
            && !id.trim().is_empty()
        {
            return id.clone();
        }
        let default = default_language_id(&ext);
        if default.is_empty() {
            ext
        } else {
            default.to_string()
        }
    }
}

/// Default LSP languageId for a file extension (without dot).
pub fn default_language_id(extension: &str) -> &'static str {
    match extension.to_ascii_lowercase().as_str() {
        "rs" => "rust",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "typescriptreact",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "javascriptreact",
        "py" | "pyi" => "python",
        _ => "",
    }
}

/// Built-in server table: rust-analyzer, typescript-language-server (tsserver
/// backed) and pyright-langserver.
pub fn default_servers() -> Vec<ServerConfig> {
    let mut ts = ServerConfig::new(
        "typescript",
        "typescript-language-server",
        &["--stdio"],
        &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"],
        &["tsconfig.json", "jsconfig.json", "package.json"],
    );
    ts.language_ids.insert("ts".into(), "typescript".into());
    ts.language_ids
        .insert("tsx".into(), "typescriptreact".into());
    ts.language_ids.insert("js".into(), "javascript".into());
    ts.language_ids
        .insert("jsx".into(), "javascriptreact".into());
    vec![
        ServerConfig::new("rust", "rust-analyzer", &[], &["rs"], &["Cargo.toml"]),
        ts,
        ServerConfig::new(
            "python",
            "pyright-langserver",
            &["--stdio"],
            &["py", "pyi"],
            &[
                "pyproject.toml",
                "requirements.txt",
                "setup.py",
                "setup.cfg",
                "tox.ini",
                "Pipfile",
            ],
        ),
    ]
}

/// Clamp an operation timeout into `[MIN_TIMEOUT_MS, MAX_TIMEOUT_MS]`.
pub fn clamp_timeout(timeout_ms: u64) -> u64 {
    timeout_ms.clamp(MIN_TIMEOUT_MS, MAX_TIMEOUT_MS)
}
