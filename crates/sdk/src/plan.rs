//! Plan mode: plan file location, system prompt reminder and prompt template.

use std::path::{Path, PathBuf};

use omnicode_session::MAIN_AGENT;

/// Plan-mode reminder with a plan file path (old
/// `plan-mode-inline-full-reminder.md`, with the `Plan file:` footer).
pub const PLAN_MODE_REMINDER: &str = "Plan mode is active. You MUST NOT make any edits (with the exception of the current plan file) or otherwise make changes to the system unless a tool request is explicitly approved. Prefer read-only tools. Use Bash only when needed; Bash follows the normal permission mode and rules. This supersedes any other instructions you have received.\n\nWorkflow:\n  1. Understand — explore the codebase with Glob, Grep, Read.\n  2. Design — converge on the best approach; consider trade-offs but aim for a single recommendation.\n  3. Review — re-read key files to verify understanding.\n  4. Write Plan — modify the plan file with Write or Edit. Use Write if the plan file does not exist yet.\n  5. Exit — call ExitPlanMode for user approval.\n\n## Handling multiple approaches\nKeep it focused: at most 2-3 meaningfully different approaches. Do NOT pad with minor variations — if one approach is clearly superior, just propose that one.\nWhen the best approach depends on user preferences, constraints, or context you don't have, use AskUserQuestion to clarify first.\nWhen you do include multiple approaches in the plan, you MUST pass them as the `options` parameter when calling ExitPlanMode, so the user can select which approach to execute at approval time.\nNEVER write multiple approaches in the plan and call ExitPlanMode without the `options` parameter — the user will only see the default approval controls with no way to choose a specific approach.\n\nAskUserQuestion is for clarifying missing requirements or user preferences that affect the plan.\nNever ask about plan approval via text or AskUserQuestion.\nYour turn must end with either AskUserQuestion (to clarify requirements or preferences) or ExitPlanMode (to request plan approval). Do NOT end your turn any other way.\nDo NOT use AskUserQuestion to ask about plan approval or reference \"the plan\" — the user cannot see the plan until you call ExitPlanMode.";

/// Path of the current plan file for a session.
pub fn plan_file_path(home: &Path, session_id: &str) -> PathBuf {
    home.join("sessions")
        .join(session_id)
        .join("agents")
        .join(MAIN_AGENT)
        .join("plans")
        .join("plan.md")
}

/// Ensure the plan file's directory exists (`EnterPlanMode`).
pub fn ensure_plan_dir(home: &Path, session_id: &str) -> std::io::Result<PathBuf> {
    let path = plan_file_path(home, session_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(path)
}

/// Create/truncate the plan file (`/plan clear`).
pub fn clear_plan_file(home: &Path, session_id: &str) -> std::io::Result<PathBuf> {
    let path = plan_file_path(home, session_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, "")?;
    Ok(path)
}

/// System prompt for the agent loop (delegates to `omnicode_prompt`).
pub fn system_prompt(cwd: &Path, plan_mode: bool, plan_file: Option<&Path>) -> String {
    system_prompt_with_skills(cwd, plan_mode, plan_file, None)
}

/// System prompt including the skills listing section when skills exist
/// (old `# Skills` section in the agent profile template). Kept as a simple
/// entry point for hosts without a session/config; the runtime uses
/// [`crate::prompt_runtime::system_prompt_for`] (identity + AGENTS.md + SYSTEM.md).
pub fn system_prompt_with_skills(
    cwd: &Path,
    plan_mode: bool,
    plan_file: Option<&Path>,
    skills_listing: Option<&str>,
) -> String {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let mut input = omnicode_prompt::PromptInput::new(cwd, home);
    input.skills_listing = skills_listing.map(str::to_string);
    let prompt = omnicode_prompt::assemble(&input);
    if !plan_mode {
        return prompt.system;
    }
    match plan_file {
        Some(path) => format!(
            "{}\n\n{PLAN_MODE_REMINDER}\n\nPlan file: {}",
            prompt.system,
            path.display()
        ),
        None => format!("{}\n\n{PLAN_MODE_REMINDER}", prompt.system),
    }
}
