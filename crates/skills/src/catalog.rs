//! Catalog: progressive listing + on-demand activation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::types::{Skill, Trust};

/// Default character budget for the skills section in a prompt.
pub const DEFAULT_PROMPT_BUDGET: usize = 6000;
/// Per-line cap for a catalog entry.
pub const DEFAULT_LINE_CHARS: usize = 200;

/// Result of activating a skill: prompt block + durable record.
#[derive(Debug, Clone, PartialEq)]
pub struct Activation {
    pub name: String,
    pub block: String,
    pub record: serde_json::Value,
}

/// All discovered skills, queryable by name.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    skills: Vec<Skill>,
    index: BTreeMap<String, usize>,
}

impl Catalog {
    pub fn new(mut skills: Vec<Skill>) -> Self {
        skills.sort_by(|a, b| a.name.cmp(&b.name));
        let index = skills
            .iter()
            .enumerate()
            .map(|(i, s)| (s.name.clone(), i))
            .collect();
        Self { skills, index }
    }

    pub fn list(&self) -> &[Skill] {
        &self.skills
    }

    pub fn len(&self) -> usize {
        self.skills.len()
    }

    pub fn is_empty(&self) -> bool {
        self.skills.is_empty()
    }

    pub fn get(&self, name: &str) -> Option<&Skill> {
        let n = crate::normalize_name(name);
        self.index.get(&n).map(|&i| &self.skills[i])
    }

    /// Skills the model may invoke via the Skill tool.
    pub fn model_invocable(&self) -> impl Iterator<Item = &Skill> {
        self.skills.iter().filter(|s| !s.disable_model_invocation)
    }

    /// System-prompt skill listing (old `getModelSkillListing`): grouped by
    /// scope (`Project`, `User`, `Extra`, `Built-in`) with name, description,
    /// when-to-use and path; over budget falls back to names + paths.
    pub fn model_listing(&self, budget_chars: usize) -> String {
        let mut items: Vec<&Skill> = self.model_invocable().collect();
        if items.is_empty() {
            return String::new();
        }
        items.sort_by_key(|s| (source_rank(s.source), s.name.clone()));
        let mut out =
            String::from("DISREGARD any earlier skill listings. Current available skills:");
        let mut group: Option<&'static str> = None;
        let mut compact = false;
        for s in items {
            let label = source_label(s.source);
            let mut piece = String::new();
            if group != Some(label) {
                piece.push_str(&format!("\n### {label}"));
            }
            if compact {
                piece.push_str(&format!("\n- {} ({})", s.name, s.path.display()));
            } else {
                piece.push_str(&format!(
                    "\n- {}: {}",
                    s.name,
                    truncate_chars(&s.description, 250)
                ));
                if let Some(w) = &s.when_to_use {
                    piece.push_str(&format!("\n  When to use: {w}"));
                }
                piece.push_str(&format!("\n  Path: {}", s.path.display()));
            }
            if out.chars().count() + piece.chars().count() > budget_chars {
                if compact {
                    break;
                }
                compact = true;
                let mut c = format!("\n### {label}");
                c.push_str(&format!("\n- {} ({})", s.name, s.path.display()));
                if out.chars().count() + c.chars().count() > budget_chars {
                    break;
                }
                out.push_str(&c);
                group = Some(label);
                continue;
            }
            out.push_str(&piece);
            group = Some(label);
        }
        out
    }

    /// Prompt section listing skills. Over budget → names + paths only.
    pub fn prompt_block(&self, budget_chars: usize) -> String {
        let mut lines = Vec::new();
        for s in self.model_invocable() {
            lines.push(format!("- {}", s.catalog_line(DEFAULT_LINE_CHARS)));
        }
        if lines.is_empty() {
            return String::new();
        }
        let header = "The following skills are available for use with the Skill tool:\n";
        let full = format!("{header}{}\n", lines.join("\n"));
        if full.chars().count() <= budget_chars {
            return full;
        }
        let mut compact = String::from(header);
        for s in self.model_invocable() {
            let item = format!("- {} ({})\n", s.name, s.path.display());
            if compact.chars().count() + item.chars().count() > budget_chars {
                break;
            }
            compact.push_str(&item);
        }
        compact
    }

    /// Activate a skill: render the prompt block and its durable record.
    /// `trigger`: `user-slash` | `model-tool` | `nested-skill`.
    pub fn activate(&self, name: &str, args: &str, trigger: &str) -> Option<Activation> {
        self.try_activate(name, args, trigger).ok()
    }

    /// Like [`Catalog::activate`], but reports why activation was refused:
    /// a skill marked `disable-model-invocation: true` can only be triggered by
    /// the user (`user-slash`), never by the model tool or a nested skill.
    pub fn try_activate(
        &self,
        name: &str,
        args: &str,
        trigger: &str,
    ) -> Result<Activation, ActivateError> {
        let skill = self
            .get(name)
            .ok_or_else(|| ActivateError::NotFound(name.to_string()))?;
        if trigger != "user-slash" && skill.disable_model_invocation {
            return Err(ActivateError::ModelInvocationDisabled(skill.name.clone()));
        }
        let args = args.trim();
        let lead = match trigger {
            "user-slash" => format!(
                "User activated the skill \"{}\". Follow the loaded skill instructions.",
                skill.name
            ),
            _ => "Skill tool loaded instructions for this request. Follow them.".to_string(),
        };
        let mut block = String::new();
        block.push_str(&lead);
        block.push_str("\n\n<skill-content name=\"");
        block.push_str(&escape_attr(&skill.name));
        block.push_str("\" source=\"");
        block.push_str(source_str(skill));
        block.push_str("\" trust=\"");
        block.push_str(trust_str(skill.trust));
        block.push_str("\">\n");
        block.push_str(&skill.body);
        if !args.is_empty() {
            block.push_str("\n\nArguments: ");
            block.push_str(args);
        }
        block.push_str("\n</skill-content>");
        let record = json!({
            "kind": "skill_activated",
            "skill_name": skill.name,
            "trigger": trigger,
            "skill_args": if args.is_empty() { serde_json::Value::Null } else { json!(args) },
            "skill_path": skill.path.display().to_string(),
            "source": source_str(skill),
            "trust": trust_str(skill.trust),
            "allowed_tools": skill.allowed_tools,
            "disallowed_tools": skill.disallowed_tools,
        });
        Ok(Activation {
            name: skill.name.clone(),
            block,
            record,
        })
    }
}

/// Why a skill activation was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActivateError {
    #[error("unknown skill '{0}'")]
    NotFound(String),
    #[error("skill '{0}' can only be triggered by the user (model invocation is disabled)")]
    ModelInvocationDisabled(String),
}

fn escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

fn source_str(s: &Skill) -> &'static str {
    match s.source {
        crate::SkillSource::User => "user",
        crate::SkillSource::Project => "project",
        crate::SkillSource::Plugin => "plugin",
        crate::SkillSource::Extra => "extra",
        crate::SkillSource::Builtin => "builtin",
    }
}

fn trust_str(t: Trust) -> &'static str {
    match t {
        Trust::Trusted => "trusted",
        Trust::Untrusted => "untrusted",
    }
}

fn source_rank(source: crate::SkillSource) -> u8 {
    match source {
        crate::SkillSource::Project => 0,
        crate::SkillSource::User => 1,
        crate::SkillSource::Extra => 2,
        crate::SkillSource::Plugin => 3,
        crate::SkillSource::Builtin => 4,
    }
}

fn source_label(source: crate::SkillSource) -> &'static str {
    match source {
        crate::SkillSource::Project => "Project",
        crate::SkillSource::User => "User",
        crate::SkillSource::Extra => "Extra",
        crate::SkillSource::Plugin => "Plugin",
        crate::SkillSource::Builtin => "Built-in",
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(3)).collect();
    format!("{cut}...")
}

/// A tiny JSON view of a catalog entry for SDK/CLI listing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSummary {
    pub name: String,
    pub description: String,
    pub when_to_use: Option<String>,
    pub source: String,
    pub trust: String,
    pub path: String,
    pub disable_model_invocation: bool,
}

impl From<&Skill> for SkillSummary {
    fn from(s: &Skill) -> Self {
        Self {
            name: s.name.clone(),
            description: s.description.clone(),
            when_to_use: s.when_to_use.clone(),
            source: source_str(s).to_string(),
            trust: trust_str(s.trust).to_string(),
            path: s.path.display().to_string(),
            disable_model_invocation: s.disable_model_invocation,
        }
    }
}
