//! Agent profile model: tool filters, sources and profile fields (0019a).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Tool/subagent filter: allow all, an explicit allow-set (with `*` globs for
/// MCP-style names such as `mcp__server__*`), or allow none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolFilter {
    All,
    Only(BTreeSet<String>),
    None,
}

impl ToolFilter {
    /// Build from tokens (already split list or comma-separated strings).
    pub fn from_tokens(tokens: &[String]) -> Self {
        let cleaned: Vec<String> = tokens
            .iter()
            .map(|token| token.trim().to_string())
            .filter(|token| !token.is_empty())
            .collect();
        if cleaned.is_empty() {
            return ToolFilter::None;
        }
        if cleaned.iter().any(|token| token == "*") {
            return ToolFilter::All;
        }
        ToolFilter::Only(cleaned.into_iter().collect())
    }

    /// Parse a comma-separated frontmatter string (`"Read, Grep"` or `"*"`).
    pub fn parse_str(raw: &str) -> Self {
        let tokens: Vec<String> = raw.split(',').map(str::to_string).collect();
        Self::from_tokens(&tokens)
    }

    pub fn is_none(&self) -> bool {
        matches!(self, ToolFilter::None) || matches!(self, ToolFilter::Only(set) if set.is_empty())
    }

    pub fn allows(&self, name: &str) -> bool {
        match self {
            ToolFilter::All => true,
            ToolFilter::None => false,
            ToolFilter::Only(set) => set.iter().any(|pattern| wildcard_match(pattern, name)),
        }
    }

    /// Entries that match no available tool name (warnings for authors).
    pub fn warnings(&self, available: &[String]) -> Vec<String> {
        let ToolFilter::Only(set) = self else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for pattern in set {
            if !available.iter().any(|tool| wildcard_match(pattern, tool)) {
                out.push(format!(
                    "tool filter entry '{pattern}' matches no available tool"
                ));
            }
        }
        out
    }

    pub fn entries(&self) -> Vec<&str> {
        match self {
            ToolFilter::Only(set) => set.iter().map(String::as_str).collect(),
            _ => Vec::new(),
        }
    }
}

/// Glob match where `*` matches any sequence of characters (and everything
/// else is literal).
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pat: Vec<char> = pattern.chars().collect();
    let txt: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None, 0usize);
    while ti < txt.len() {
        if pi < pat.len() && pat[pi] == txt[ti] {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(star_idx) = star {
            pi = star_idx + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == '*' {
        pi += 1;
    }
    pi == pat.len()
}

/// Where an agent profile came from (higher priority in discovery).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentSource {
    Builtin,
    Plugin { id: String },
    User { path: PathBuf },
    Extra { path: PathBuf },
    Project { path: PathBuf },
    Explicit { path: PathBuf },
}

impl AgentSource {
    pub fn priority(&self) -> u8 {
        match self {
            AgentSource::Explicit { .. } => 5,
            AgentSource::Project { .. } => 4,
            AgentSource::Extra { .. } => 3,
            AgentSource::User { .. } => 2,
            AgentSource::Plugin { .. } => 1,
            AgentSource::Builtin => 0,
        }
    }

    pub fn label(&self) -> String {
        match self {
            AgentSource::Builtin => "builtin".into(),
            AgentSource::Plugin { id } => format!("plugin:{id}"),
            AgentSource::User { .. } => "user".into(),
            AgentSource::Extra { .. } => "extra".into(),
            AgentSource::Project { .. } => "project".into(),
            AgentSource::Explicit { .. } => "explicit".into(),
        }
    }
}

/// One resolved agent profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentProfile {
    pub name: String,
    pub description: String,
    pub when_to_use: Option<String>,
    /// System prompt body (template variables preserved until render time).
    pub body: String,
    pub tools: ToolFilter,
    pub disallowed_tools: ToolFilter,
    pub subagents: ToolFilter,
    pub is_builtin: bool,
    pub source: AgentSource,
    /// Whether this file may replace a builtin profile.
    #[serde(default)]
    pub override_builtin: bool,
}

impl AgentProfile {
    pub fn tool_allowed(&self, name: &str) -> bool {
        self.tools.allows(name) && !self.disallowed_tools.allows(name)
    }

    pub fn subagent_allowed(&self, name: &str) -> bool {
        self.subagents.allows(name)
    }

    pub fn can_spawn_subagents(&self) -> bool {
        !self.subagents.is_none()
    }
}

/// Validate a kebab-case agent name (`coder`, `my-reviewer`).
pub fn validate_agent_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 64 {
        return Err("agent name must be 1-64 characters".into());
    }
    if name.starts_with('-') || name.ends_with('-') {
        return Err("agent name must be kebab-case (no leading/trailing '-')".into());
    }
    for segment in name.split('-') {
        if segment.is_empty()
            || !segment
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        {
            return Err(
                "agent name must be kebab-case (lowercase letters, digits, single '-')".into(),
            );
        }
    }
    Ok(())
}

/// Normalize a file stem/path into a kebab-case default agent name.
pub fn default_name_from_path(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_globs() {
        let only = ToolFilter::from_tokens(&["Read".into(), "mcp__github__*".into()]);
        assert!(only.allows("Read"));
        assert!(only.allows("mcp__github__create_issue"));
        assert!(!only.allows("Write"));
        assert!(ToolFilter::from_tokens(&["*".into()]).allows("Anything"));
        assert_eq!(ToolFilter::from_tokens(&[]), ToolFilter::None);
        assert_eq!(
            ToolFilter::parse_str("Read, Grep"),
            ToolFilter::Only(["Read", "Grep"].iter().map(|s| s.to_string()).collect())
        );
        let warnings = only.warnings(&["Read".into()]);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("mcp__github__*"));
        assert!(wildcard_match("a*b*c", "aXXbYYc"));
        assert!(!wildcard_match("a*b", "ac"));
    }

    #[test]
    fn validates_kebab_names() {
        assert!(validate_agent_name("coder").is_ok());
        assert!(validate_agent_name("my-reviewer-2").is_ok());
        assert!(validate_agent_name("MyAgent").is_err());
        assert!(validate_agent_name("my_agent").is_err());
        assert!(validate_agent_name("-bad").is_err());
        assert!(validate_agent_name("a--b").is_err());
    }
}
