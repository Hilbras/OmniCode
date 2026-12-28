//! Skill types: frontmatter, source, trust.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Where a skill came from. Determines trust and prompt wrapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillSource {
    User,
    Project,
    Plugin,
    Extra,
    Builtin,
}

impl SkillSource {
    /// Trust label: user-global + builtin are trusted; project/plugin/extra untrusted.
    pub fn trust(self) -> Trust {
        match self {
            SkillSource::User | SkillSource::Builtin => Trust::Trusted,
            SkillSource::Project | SkillSource::Plugin | SkillSource::Extra => Trust::Untrusted,
        }
    }
}

/// Prompt-wrapping trust level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trust {
    Trusted,
    Untrusted,
}

/// Parsed `SKILL.md` frontmatter. Unknown keys are kept in `extra`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SkillFrontmatter {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(
        default,
        rename = "when_to_use",
        alias = "when-to-use",
        alias = "whenToUse"
    )]
    pub when_to_use: Option<String>,
    #[serde(
        default,
        rename = "disable-model-invocation",
        alias = "disableModelInvocation"
    )]
    pub disable_model_invocation: bool,
    #[serde(default, rename = "user-invocable")]
    pub user_invocable: Option<bool>,
    #[serde(
        default,
        rename = "allowed-tools",
        alias = "allowedTools",
        alias = "allowed_tools"
    )]
    pub allowed_tools: Option<ToolList>,
    #[serde(
        default,
        rename = "disallowed-tools",
        alias = "disallowedTools",
        alias = "disallowed_tools"
    )]
    pub disallowed_tools: Option<ToolList>,
    #[serde(
        default,
        rename = "argument-hint",
        alias = "argument-hint",
        alias = "argumentHint"
    )]
    pub argument_hint: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub triggers: Option<Vec<String>>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// `allowed-tools` accepts a list or a comma-separated string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolList {
    List(Vec<String>),
    Comma(String),
}

impl ToolList {
    pub fn to_vec(&self) -> Vec<String> {
        match self {
            ToolList::List(v) => v
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            ToolList::Comma(s) => s
                .split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect(),
        }
    }
}

/// One parsed skill ready to list and activate.
#[derive(Debug, Clone, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub when_to_use: Option<String>,
    pub body: String,
    pub path: PathBuf,
    pub dir: PathBuf,
    pub source: SkillSource,
    pub trust: Trust,
    pub allowed_tools: Vec<String>,
    pub disallowed_tools: Vec<String>,
    pub disable_model_invocation: bool,
    pub argument_hint: Option<String>,
    pub version: Option<String>,
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl Skill {
    /// One-line catalog entry: `name: description [ — when_to_use]`.
    pub fn catalog_line(&self, max_chars: usize) -> String {
        let mut line = format!("{}: {}", self.name, flatten(&self.description));
        if let Some(w) = &self.when_to_use {
            line.push_str(" — ");
            line.push_str(&flatten(w));
        }
        if line.chars().count() > max_chars {
            line = line
                .chars()
                .take(max_chars.saturating_sub(1))
                .collect::<String>()
                + "…";
        }
        line
    }

    /// Keys that may auto-load without explicit trust (ZCode's SAFE_FRONTMATTER_KEYS).
    pub fn safe_to_auto_load(&self) -> bool {
        const SAFE: &[&str] = &[
            "name",
            "description",
            "when_to_use",
            "license",
            "metadata",
            "version",
            "allowed-tools",
            "disable-model-invocation",
            "user-invocable",
            "argument-hint",
            "triggers",
            "model",
            "disallowed-tools",
        ];
        self.extra.keys().all(|k| SAFE.contains(&k.as_str()))
    }
}

/// Normalize a skill name for comparison (lowercase, trim).
pub fn normalize_name(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Collapse newlines/whitespace to one line (prompt-injection flattening).
pub fn flatten(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
