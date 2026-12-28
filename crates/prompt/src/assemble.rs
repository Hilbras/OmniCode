//! Prompt assembly: fixed section order, variable table, `SYSTEM.md` override,
//! cache-prefix hash.

use crate::model::{PromptInput, SystemPrompt};
use crate::templates::{Vars, render};
use crate::{
    agents_md, behavior, coding, context_management, environment, identity, style, system_md,
    tools_guide,
};

const SKILLS_SECTION_PROSE: &str = include_str!("text/skills_section_prose.md");

/// blake3 hex hash of the rendered prompt (cache-prefix digest).
pub(crate) fn hash_text(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

/// Assemble the system prompt for `input`.
pub fn assemble(input: &PromptInput) -> SystemPrompt {
    let cwd_listing = environment::cwd_listing(&input.cwd, environment::DEFAULT_LISTING_LIMIT);
    let agents_section = match &input.agents_md_override {
        Some(section) => section.trim().to_string(),
        None => {
            let agents = agents_md::discover(&input.cwd);
            agents_md::render_section(&agents)
        }
    };
    let additional_dirs_section = additional_dirs_section(&input.additional_dirs);
    let skills_section = skills_section(input.skills_listing.as_deref());
    let plugin_sections = input
        .plugin_sections
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();
    let memory_guidance = input
        .memory_guidance
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();

    let mut vars = Vars::new();
    vars.insert("product_name".to_string(), input.product_name.clone());
    vars.insert("product_slug".to_string(), input.product_slug.clone());
    vars.insert("model".to_string(), input.model.clone());
    vars.insert("os".to_string(), input.os.clone());
    vars.insert("shell".to_string(), input.shell.clone());
    vars.insert("cwd".to_string(), input.cwd.display().to_string());
    vars.insert("cwd_listing".to_string(), cwd_listing);
    vars.insert("date".to_string(), environment::date_utc(input.now_ms));
    vars.insert(
        "additional_dirs_section".to_string(),
        additional_dirs_section,
    );
    vars.insert("agents_md".to_string(), agents_section);
    vars.insert("skills_section".to_string(), skills_section);
    vars.insert("plugin_sections".to_string(), plugin_sections);
    vars.insert("memory_guidance".to_string(), memory_guidance);
    vars.insert(
        "reply_style_guide".to_string(),
        input.reply_style_guide.clone(),
    );
    vars.insert(
        "notify_user_guidance".to_string(),
        input.notify_user_guidance.clone(),
    );
    vars.insert("role_additional".to_string(), input.role_additional.clone());
    vars.insert("base_prompt".to_string(), String::new());

    let parts: Vec<String> = [
        identity::section(&vars),
        style::section(&vars),
        tools_guide::section(&vars),
        vars.get("memory_guidance").cloned().unwrap_or_default(),
        coding::section(&vars),
        behavior::section(&vars),
        context_management::section(&vars),
        environment::section(&vars),
        vars.get("agents_md").cloned().unwrap_or_default(),
        vars.get("skills_section").cloned().unwrap_or_default(),
        vars.get("plugin_sections").cloned().unwrap_or_default(),
    ]
    .into_iter()
    .map(|part| part.trim().to_string())
    .filter(|part| !part.is_empty())
    .collect();
    let base = parts.join("\n\n");
    vars.insert("base_prompt".to_string(), base.clone());

    let system = match system_md::load(&input.home) {
        Some(template) => system_md::render_template(&template, &vars),
        None => base,
    };
    SystemPrompt::new(system)
}

fn additional_dirs_section(dirs: &[String]) -> String {
    let dirs: Vec<&str> = dirs
        .iter()
        .map(|d| d.trim())
        .filter(|d| !d.is_empty())
        .collect();
    if dirs.is_empty() {
        return String::new();
    }
    let mut out = String::from("Additional workspace directories:\n");
    for dir in dirs {
        out.push_str("- ");
        out.push_str(dir);
        out.push('\n');
    }
    out.trim_end().to_string()
}

fn skills_section(listing: Option<&str>) -> String {
    let Some(listing) = listing.map(str::trim).filter(|l| !l.is_empty()) else {
        return String::new();
    };
    format!("# Skills\n\n{SKILLS_SECTION_PROSE}\n\n## Available skills\n\n{listing}")
}

/// Render a bare template (exposed for tests of the variable table).
pub fn render_with(template: &str, vars: &Vars) -> String {
    render(template, vars)
}
