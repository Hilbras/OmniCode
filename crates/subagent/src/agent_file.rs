//! Agent `.md` file parser: YAML frontmatter + markdown system prompt body
//! (spec 0019a).

use std::path::Path;

use serde::Deserialize;

use crate::builtins::default_subagents_filter;
use crate::profile::{
    AgentProfile, AgentSource, ToolFilter, default_name_from_path, validate_agent_name,
};

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ListOrString {
    List(Vec<String>),
    Text(String),
}

impl ListOrString {
    fn to_filter(&self) -> ToolFilter {
        match self {
            ListOrString::List(items) => ToolFilter::from_tokens(items),
            ListOrString::Text(text) => ToolFilter::parse_str(text),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Frontmatter {
    name: Option<String>,
    description: Option<String>,
    #[serde(rename = "whenToUse", alias = "when_to_use", alias = "when-to-use")]
    when_to_use: Option<String>,
    #[serde(rename = "override")]
    override_builtin: Option<bool>,
    tools: Option<ListOrString>,
    #[serde(
        rename = "disallowedTools",
        alias = "disallowed_tools",
        alias = "disallowed-tools"
    )]
    disallowed_tools: Option<ListOrString>,
    subagents: Option<ListOrString>,
}

/// Split markdown text into `(frontmatter_yaml, body)`.
pub fn split_frontmatter(text: &str) -> Option<(String, &str)> {
    let bytes = text.as_bytes();
    let mut pos = 0usize;
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        pos = 3;
    }
    let line_end = text[pos..].find('\n')? + pos;
    if text[pos..line_end].trim() != "---" {
        return None;
    }
    let fm_start = line_end + 1;
    let mut cursor = fm_start;
    while cursor <= text.len() {
        let next_end = text[cursor..]
            .find('\n')
            .map(|i| cursor + i)
            .unwrap_or(text.len());
        let line = &text[cursor..next_end];
        if line.trim() == "---" || line.trim() == "..." {
            let body_start = if next_end < text.len() {
                next_end + 1
            } else {
                text.len()
            };
            return Some((text[fm_start..cursor].to_string(), &text[body_start..]));
        }
        if next_end >= text.len() {
            break;
        }
        cursor = next_end + 1;
    }
    None
}

/// Parse an agent file from text. Returns a descriptive error for invalid
/// files (discovery skips these with warnings; `--agent-file` fails).
pub fn parse_agent_text(
    text: &str,
    path: &Path,
    source: AgentSource,
) -> Result<AgentProfile, String> {
    let (frontmatter, body) = split_frontmatter(text)
        .ok_or_else(|| format!("missing frontmatter in {}", path.display()))?;
    let front: Frontmatter = serde_yaml_ng::from_str(&frontmatter)
        .map_err(|e| format!("invalid frontmatter in {}: {e}", path.display()))?;
    let name = front
        .name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| default_name_from_path(path));
    validate_agent_name(&name).map_err(|e| format!("{e} in {}", path.display()))?;
    let description = front
        .description
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty())
        .ok_or_else(|| format!("missing description in {}", path.display()))?;
    let when_to_use = front
        .when_to_use
        .map(|w| w.trim().to_string())
        .filter(|w| !w.is_empty());
    let tools = front
        .tools
        .as_ref()
        .map(ListOrString::to_filter)
        .unwrap_or(ToolFilter::All);
    let disallowed_tools = front
        .disallowed_tools
        .as_ref()
        .map(ListOrString::to_filter)
        .unwrap_or(ToolFilter::None);
    let subagents = front
        .subagents
        .as_ref()
        .map(ListOrString::to_filter)
        .unwrap_or_else(default_subagents_filter);
    Ok(AgentProfile {
        name,
        description,
        when_to_use,
        body: body.trim().to_string(),
        tools,
        disallowed_tools,
        subagents,
        is_builtin: false,
        source,
        override_builtin: front.override_builtin.unwrap_or(false),
    })
}

/// Read and parse one agent `.md` file.
pub fn parse_agent_file(path: &Path, source: AgentSource) -> Result<AgentProfile, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    parse_agent_text(&text, path, source)
}

/// Strict parse for an explicit `--agent-file` path.
pub fn load_explicit_agent(path: &Path) -> Result<AgentProfile, String> {
    let source = AgentSource::Explicit {
        path: path.to_path_buf(),
    };
    parse_agent_file(path, source)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(name: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(format!("/agents/{name}.md"))
    }

    #[test]
    fn parses_frontmatter_defaults_and_lists() {
        let text = "---\nname: reviewer\ndescription: Reviews code\nwhenToUse: For reviews\ntools: [Read, \"mcp__gh__*\"]\ndisallowedTools: Write, Edit\nsubagents: \"*\"\nunknownField: ignored\noverride: true\n---\n\nYou review ${cwd}.\n";
        let profile = parse_agent_text(text, &path("ignored"), AgentSource::Builtin).unwrap();
        assert_eq!(profile.name, "reviewer");
        assert_eq!(profile.description, "Reviews code");
        assert_eq!(profile.when_to_use.as_deref(), Some("For reviews"));
        assert!(profile.override_builtin);
        assert_eq!(profile.body, "You review ${cwd}.");
        assert!(profile.tool_allowed("Read"));
        assert!(profile.tool_allowed("mcp__gh__pr"));
        assert!(!profile.tool_allowed("Write"));
        assert!(!profile.tool_allowed("Edit"));
        assert!(profile.subagent_allowed("anything"));
        assert!(!profile.is_builtin);
    }

    #[test]
    fn defaults_filename_name_all_tools_and_delegation() {
        let text = "---\ndescription: Custom agent\n---\nBody\n";
        let profile = parse_agent_text(text, &path("my-agent"), AgentSource::Builtin).unwrap();
        assert_eq!(profile.name, "my-agent");
        assert!(profile.tool_allowed("Bash"));
        assert!(profile.subagent_allowed("coder"));
        assert!(profile.subagent_allowed("explore"));
        assert!(profile.subagent_allowed("plan"));
        assert!(!profile.subagent_allowed("other"));

        let disabled = "---\ndescription: d\ntools: []\nsubagents: []\n---\nb";
        let profile = parse_agent_text(disabled, &path("x"), AgentSource::Builtin).unwrap();
        assert!(!profile.tool_allowed("Read"));
        assert!(!profile.can_spawn_subagents());
    }

    #[test]
    fn rejects_missing_or_invalid_fields() {
        for (text, needle) in [
            ("no frontmatter", "missing frontmatter"),
            ("---\nname: Bad_Name\ndescription: d\n---\nb", "kebab-case"),
            ("---\nname: ok\n---\nb", "missing description"),
            (
                "---\nname: [bad]\ndescription: d\n---\nb",
                "invalid frontmatter",
            ),
        ] {
            let err = parse_agent_text(text, &path("ok"), AgentSource::Builtin).unwrap_err();
            assert!(err.contains(needle), "expected {needle:?}, got {err:?}");
        }
    }
}
