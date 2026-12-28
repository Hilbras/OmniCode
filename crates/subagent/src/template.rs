//! Agent body template rendering (spec 0019a): same `${var}` table as the
//! prompt, unknown placeholders preserved, `${base_prompt}` embeds the default
//! prompt body, bare `$` is always safe.

use omnicode_prompt::Vars;
use omnicode_prompt::templates::render;

/// Render an agent body template with `vars` plus `base_prompt`.
pub fn render_agent_body(template: &str, vars: &Vars, base_prompt: &str) -> String {
    let mut merged = vars.clone();
    merged.insert("base_prompt".to_string(), base_prompt.to_string());
    render(template, &merged)
}

/// Render an agent body that contains `${base_prompt}` with a separator: when
/// the template is only `${base_prompt}` the default prompt is returned alone.
pub fn render_agent_body_trimmed(template: &str, vars: &Vars, base_prompt: &str) -> String {
    render_agent_body(template, vars, base_prompt)
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_unknown_and_embeds_base_prompt() {
        let mut vars = Vars::new();
        vars.insert("cwd".into(), "/ws".into());
        vars.insert("product_name".into(), "OmniCode".into());
        let out = render_agent_body(
            "You are ${product_name} in ${cwd}. ${unknown} costs $5.\n\n${base_prompt}",
            &vars,
            "BASE",
        );
        assert_eq!(out, "You are OmniCode in /ws. ${unknown} costs $5.\n\nBASE");
        assert_eq!(render_agent_body("${base_prompt}", &vars, "BASE"), "BASE");
    }
}
