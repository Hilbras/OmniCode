//! Built-in skills shipped with the TUI (spec 0028a): slash commands backed by
//! bundled instruction bodies, including the dotted `sub-skill.review` /
//! `sub-skill.consolidate` variants.

use std::collections::BTreeMap;
use std::path::PathBuf;

use omnicode_sdk::skills::{Skill, SkillSource, Trust};

pub struct BuiltinSubSkill {
    pub name: &'static str,
    pub description: &'static str,
    pub body: &'static str,
}

pub struct BuiltinSkill {
    pub name: &'static str,
    pub description: &'static str,
    pub argument_hint: &'static str,
    pub body: &'static str,
    pub sub_skills: &'static [BuiltinSubSkill],
}

pub const BUILTIN_SKILLS: &[BuiltinSkill] = &[
    BuiltinSkill {
        name: "mcp-config",
        description: "Configure MCP servers for this project",
        argument_hint: "",
        body: "# Configure MCP servers\n\nHelp the user configure MCP servers for this project. Inspect `<home>/mcp.json` and `<workspace>/.omnicode/mcp.json`, propose the server entry (stdio command or remote URL), and tell the user to add or test it with `/mcp` or `omnicode mcp test <name>`. Never write secrets into the config file.",
        sub_skills: &[],
    },
    BuiltinSkill {
        name: "custom-theme",
        description: "Create or edit a custom terminal UI theme",
        argument_hint: "",
        body: "# Custom terminal UI theme\n\nHelp the user create or edit a custom theme for the terminal UI. Theme preferences live in `<home>/tui.toml` (`theme`, `editor`, `notifications`, `auto_update`); use the existing dark and light palettes as the base and keep contrast accessible.",
        sub_skills: &[],
    },
    BuiltinSkill {
        name: "update-config",
        description: "Update OmniCode configuration",
        argument_hint: "[request]",
        body: "# Update OmniCode configuration\n\nInspect `<home>/config.toml` and apply the user's requested configuration change. Preserve unrelated sections, explain the setting and its effect, and keep secrets out of the file (use `api_key_env` or the credential store).",
        sub_skills: &[],
    },
    BuiltinSkill {
        name: "check-omnicode-docs",
        description: "Check the OmniCode documentation for this project",
        argument_hint: "",
        body: "# Check OmniCode documentation\n\nReview the repository README, `docs/` and `AGENTS.md` for consistency with the actual behavior. Report stale commands, configuration keys or workflow steps and suggest concrete edits; do not rewrite unrelated documentation.",
        sub_skills: &[],
    },
    BuiltinSkill {
        name: "import-from-cc-codex",
        description: "Import configuration from Claude Code or Codex",
        argument_hint: "",
        body: "# Import from Claude Code or Codex\n\nLook for compatible configuration in `.claude/`, `CLAUDE.md`, `.codex/` or `AGENTS.md`. Map MCP servers, skills, agent files and instructions into OmniCode's config and workspace layout, asking before overwriting existing entries.",
        sub_skills: &[],
    },
    BuiltinSkill {
        name: "sub-skill",
        description: "Run a sub-skill (review or consolidate)",
        argument_hint: "[review|consolidate] [args]",
        body: "# Sub-skill dispatcher\n\nRun one of the built-in sub-skills: `review` reviews the current changes; `consolidate` consolidates the conversation and project state into a concise handoff. Invoke `/sub-skill.review` or `/sub-skill.consolidate` directly.",
        sub_skills: &[
            BuiltinSubSkill {
                name: "review",
                description: "Review the current changes for correctness and tests",
                body: "# Review\n\nReview the current changes for correctness, tests, security and clarity. List concrete findings with file references first, then questions and suggested follow-ups. Do not edit files unless asked.",
            },
            BuiltinSubSkill {
                name: "consolidate",
                description: "Consolidate conversation and project context into a handoff",
                body: "# Consolidate\n\nConsolidate the conversation and project state into a concise handoff: goal, decisions, changed files, open questions and next steps. Keep it short enough to paste into a new session.",
            },
        ],
    },
];

fn skill_from(
    name: &str,
    description: &str,
    argument_hint: &str,
    body: &str,
    path: String,
) -> Skill {
    let mut extra = BTreeMap::new();
    if !argument_hint.is_empty() {
        extra.insert(
            "argument-hint".to_string(),
            serde_json::Value::String(argument_hint.to_string()),
        );
    }
    Skill {
        name: name.to_string(),
        description: description.to_string(),
        when_to_use: None,
        body: body.to_string(),
        path: PathBuf::from(path),
        dir: PathBuf::from("builtin"),
        source: SkillSource::Builtin,
        trust: Trust::Trusted,
        allowed_tools: Vec::new(),
        disallowed_tools: Vec::new(),
        disable_model_invocation: false,
        argument_hint: (!argument_hint.is_empty()).then(|| argument_hint.to_string()),
        version: None,
        extra,
    }
}

/// Every built-in skill including dotted sub-skill variants, for the combined
/// catalog and `/skills`.
pub fn catalog_skills() -> Vec<Skill> {
    let mut out = Vec::new();
    for skill in BUILTIN_SKILLS {
        out.push(skill_from(
            skill.name,
            skill.description,
            skill.argument_hint,
            skill.body,
            format!("builtin/{}.md", skill.name),
        ));
        for sub in skill.sub_skills {
            let name = format!("{}.{}", skill.name, sub.name);
            let body = format!("{}\n\n---\n\n{}", skill.body, sub.body);
            out.push(skill_from(
                &name,
                sub.description,
                "",
                &body,
                format!("builtin/{name}.md"),
            ));
        }
    }
    out
}

/// Resolve a built-in skill by exact name (including `parent.sub` variants).
pub fn resolve(name: &str) -> Option<Skill> {
    let normalized = omnicode_sdk::skills::normalize_name(name);
    for skill in BUILTIN_SKILLS {
        if normalized == skill.name {
            return Some(skill_from(
                skill.name,
                skill.description,
                skill.argument_hint,
                skill.body,
                format!("builtin/{}.md", skill.name),
            ));
        }
        if let Some(sub_name) = normalized.strip_prefix(&format!("{}.", skill.name))
            && let Some(sub) = skill.sub_skills.iter().find(|s| s.name == sub_name)
        {
            let name = format!("{}.{}", skill.name, sub.name);
            let body = format!("{}\n\n---\n\n{}", skill.body, sub.body);
            return Some(skill_from(
                &name,
                sub.description,
                "",
                &body,
                format!("builtin/{name}.md"),
            ));
        }
    }
    None
}

/// True for `sub-skill.review` / `sub-skill.consolidate` style names.
pub fn is_sub_skill_dotted(name: &str) -> bool {
    let normalized = omnicode_sdk::skills::normalize_name(name);
    BUILTIN_SKILLS.iter().any(|skill| {
        !skill.sub_skills.is_empty()
            && normalized
                .strip_prefix(&format!("{}.", skill.name))
                .is_some_and(|sub| skill.sub_skills.iter().any(|s| s.name == sub))
    })
}

/// Built-in command names (for the command table and tests).
pub fn command_names() -> Vec<&'static str> {
    BUILTIN_SKILLS.iter().map(|skill| skill.name).collect()
}
