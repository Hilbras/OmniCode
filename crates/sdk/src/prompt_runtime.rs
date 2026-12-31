//! Prompt assembly wiring: builds the system prompt for one turn from config,
//! skills and workspace context, and computes the date reminder for a turn.

use std::collections::BTreeMap;
use std::path::Path;

use omnicode_config::Config;
use omnicode_prompt::{PromptInput, SystemPrompt, assemble, environment, reminders};
use omnicode_tools::hints::HintCache;

use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Maximum bytes read from `$OMNICODE_HOME/SOUL.md` into the style guide.
pub const SOUL_MAX_BYTES: usize = 4 * 1024;

/// Load `$OMNICODE_HOME/SOUL.md` (≤4 KiB, lossy UTF-8) into the reply-style
/// guide. Missing/unreadable/blank files yield an empty guide.
pub fn load_soul(home: &Path) -> String {
    let bytes = match std::fs::read(home.join("SOUL.md")) {
        Ok(bytes) => bytes,
        Err(_) => return String::new(),
    };
    let slice = if bytes.len() > SOUL_MAX_BYTES {
        &bytes[..SOUL_MAX_BYTES]
    } else {
        &bytes[..]
    };
    String::from_utf8_lossy(slice).trim().to_string()
}

/// Seed a session hint cache with the AGENTS.md files already included in the
/// startup prompt, so per-tool subdirectory hints skip them until they change.
pub fn seed_hint_cache(cache: &HintCache, cwd: &Path) {
    let agents = omnicode_prompt::agents_md::discover(cwd);
    cache.seed_startup_hashes(agents.files.into_iter().map(|file| (file.path, file.hash)));
}

/// Build the production prompt input for one render with an explicit clock.
///
/// `system_prompt_for` calls this with the wall clock; deterministic surfaces
/// (prompt-surface fixtures) call it with a pinned `now_ms` and synthetic paths.
pub fn prompt_input(
    config: &Config,
    cwd: &Path,
    home: &Path,
    model: &str,
    now_ms: u64,
    skills_listing: Option<&str>,
) -> PromptInput {
    prompt_input_with_baseline(config, cwd, home, model, now_ms, skills_listing, None, true)
}

/// [See `prompt_input`]; when `baseline` is present, instruction sources are
/// rendered from stored values (identity/AGENTS/skills/plugins) instead of
/// live discovery, keeping the cached prompt prefix stable across turns.
/// Project-local additional dirs load only when `trusted`.
#[allow(clippy::too_many_arguments)]
pub fn prompt_input_with_baseline(
    config: &Config,
    cwd: &Path,
    home: &Path,
    model: &str,
    now_ms: u64,
    skills_listing: Option<&str>,
    baseline: Option<&BTreeMap<String, String>>,
    trusted: bool,
) -> PromptInput {
    let identity = config.identity.resolve();
    let mut input = PromptInput::new(cwd, home);
    input.additional_dirs = crate::workspace::additional_dir_strings_trusted(config, cwd, trusted);
    input.product_name = identity.name;
    input.product_slug = identity.slug;
    input.model = model.to_string();
    input.now_ms = now_ms;
    input.skills_listing = skills_listing.map(str::to_string);
    input.reply_style_guide = load_soul(home);
    if let Some(baseline) = baseline {
        use crate::instruction_delta::{KEY_AGENTS, KEY_IDENTITY, KEY_PLUGINS, KEY_SKILLS};
        if let Some(value) = baseline.get(KEY_IDENTITY)
            && let (Some(name), slug) = crate::instruction_delta::baseline_identity(value)
        {
            input.product_name = name;
            input.product_slug = slug.unwrap_or(input.product_slug);
        }
        input.agents_md_override = Some(baseline.get(KEY_AGENTS).cloned().unwrap_or_default());
        input.skills_listing = baseline.get(KEY_SKILLS).cloned();
        input.plugin_sections = baseline.get(KEY_PLUGINS).cloned();
    }
    input
}

/// Build the system prompt for one turn (old `system.md`, AGENTS.md, skills,
/// optional `$OMNICODE_HOME/SYSTEM.md` override). The plan-mode reminder is
/// appended after the cacheable base prompt.
pub fn system_prompt_for(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    model: &str,
    plan_mode: bool,
    plan_file: Option<&Path>,
    skills_listing: Option<&str>,
) -> SystemPrompt {
    system_prompt_for_with_baseline(
        handle,
        config,
        cwd,
        model,
        plan_mode,
        plan_file,
        skills_listing,
        None,
    )
}

/// Like [`system_prompt_for`], rendering instruction sources from stored
/// baseline values when present (spec 0042d).
#[allow(clippy::too_many_arguments)]
pub fn system_prompt_for_with_baseline(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    model: &str,
    plan_mode: bool,
    plan_file: Option<&Path>,
    skills_listing: Option<&str>,
    baseline: Option<&BTreeMap<String, String>>,
) -> SystemPrompt {
    let input = prompt_input_with_baseline(
        config,
        cwd,
        handle.home(),
        model,
        omnicode_kernel::now_ms().max(0) as u64,
        skills_listing,
        baseline,
        handle.trusted(),
    );
    finalize_prompt(input, plan_mode, plan_file)
}

/// Like [`system_prompt_for_with_baseline`] with an explicit pre-rendered
/// `memory_guidance` value (spec 0022b); `None` keeps the memory section out.
#[allow(clippy::too_many_arguments)]
pub fn system_prompt_for_with_memory(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    model: &str,
    plan_mode: bool,
    plan_file: Option<&Path>,
    skills_listing: Option<&str>,
    baseline: Option<&BTreeMap<String, String>>,
    memory_guidance: Option<String>,
) -> SystemPrompt {
    let mut input = prompt_input_with_baseline(
        config,
        cwd,
        handle.home(),
        model,
        omnicode_kernel::now_ms().max(0) as u64,
        skills_listing,
        baseline,
        handle.trusted(),
    );
    input.memory_guidance = memory_guidance;
    finalize_prompt(input, plan_mode, plan_file)
}

fn finalize_prompt(input: PromptInput, plan_mode: bool, plan_file: Option<&Path>) -> SystemPrompt {
    let prompt = assemble(&input);
    if !plan_mode {
        return prompt;
    }
    let tail = match plan_file {
        Some(path) => format!(
            "{}\n\nPlan file: {}",
            crate::plan::PLAN_MODE_REMINDER,
            path.display()
        ),
        None => crate::plan::PLAN_MODE_REMINDER.to_string(),
    };
    prompt.with_appended(&tail)
}

/// Date reminder for a turn, when due.
///
/// `events` must be the events recorded *before* the current prompt (exclude
/// the current `prompt_submitted`). The reference date is the last previous
/// `prompt_submitted` — session-created/note events do not count as a turn, so
/// the first prompt always gets a reminder. Same-date → `None`.
pub fn date_reminder_for(events: &[SdkEvent], now_ms: u64) -> Option<String> {
    let today = environment::date_utc(now_ms);
    let last_date = events
        .iter()
        .filter(|event| event.kind == "prompt_submitted")
        .filter_map(|event| u64::try_from(event.ts).ok())
        .max()
        .map(environment::date_utc);
    match last_date {
        Some(date) if date == today => None,
        _ => Some(reminders::date_reminder(now_ms)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(seq: u64, ts: i64) -> SdkEvent {
        SdkEvent {
            seq,
            kind: "prompt_submitted".into(),
            ts,
            session_id: "s".into(),
            agent_id: "main".into(),
            payload: serde_json::json!({"text": "hi"}),
            hash: String::new(),
        }
    }

    #[test]
    fn date_reminder_first_turn_and_same_day() {
        // 2026-12-25 12:00 UTC
        let noon = 1_798_200_000_000u64;
        assert!(date_reminder_for(&[], noon).is_some());
        let same_day_earlier = event(1, 1_798_156_800_000);
        assert!(date_reminder_for(&[same_day_earlier], noon).is_none());
    }

    #[test]
    fn date_reminder_after_date_change() {
        let yesterday = 1_798_156_800_000i64; // 2026-12-25 00:00 UTC
        let tomorrow_noon = 1_798_156_800_000u64 + 36 * 3_600_000; // 2026-12-26 12:00 UTC
        let rem = date_reminder_for(&[event(1, yesterday)], tomorrow_noon).unwrap();
        assert!(rem.contains("<system-reminder>"), "{rem}");
        assert!(rem.contains("The current date is 2026-12-26."), "{rem}");
    }
}
