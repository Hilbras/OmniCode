//! Headless prompt mode: `omnicode -p`, `--input-format`, stream-json/text
//! output, json-schema validation, headless goals and the print-mode
//! background policy loop (spec 0027b / 0020b).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use omnicode_config::PrintBackgroundMode;
use omnicode_sdk::task_runtime::{notify::build_task_notification, session_task_manager};
use omnicode_sdk::tools::TaskPort;
use omnicode_sdk::tools::goal::{GOAL_CONTINUATION_PROMPT, GoalStatus};
use omnicode_sdk::{Harness, SessionHandle};
use omnicode_tui::goal_cmd::{ParsedGoalCommand, parse_goal_command};

use crate::agent_select::AgentSelection;
use crate::json_schema;
use crate::prompt_output::{OutputFormat, PromptWriter};

/// Guard against a runaway headless goal: pause after this many continuation
/// turns.
const MAX_GOAL_CONTINUATION_TURNS: u32 = 32;

/// Everything one prompt-mode run needs (root `-p` flags or `prompt` subcommand).
pub struct PromptRun {
    pub text: String,
    pub model: Option<String>,
    /// Explicit session id to resume (never `""` in prompt mode).
    pub session: Option<String>,
    pub continue_last: bool,
    pub agent: Option<AgentSelection>,
    pub output_format: OutputFormat,
    pub json_schema: Option<PathBuf>,
    pub skills_dirs: Vec<PathBuf>,
    pub add_dirs: Vec<PathBuf>,
}

/// Run one headless prompt (or a headless goal loop). Returns the process exit
/// code (0 success, 3 blocked goal, 6 paused goal); errors print `error: …`
/// and exit 1.
pub fn run_prompt(home: &Path, cwd: Option<PathBuf>, run: PromptRun) -> Result<u8, String> {
    let cwd = cwd.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let schema = match &run.json_schema {
        Some(path) => Some(json_schema::load_schema(path)?),
        None => None,
    };
    let trusted = omnicode_tui::trust_store::is_trusted(home, &cwd);
    let options = omnicode_sdk::harness::HarnessOptions::new(home)
        .with_cwd(&cwd)
        .with_trusted(trusted)
        .with_print_mode(true)
        .with_skills_dirs(run.skills_dirs.clone())
        .with_additional_dirs(run.add_dirs.clone());
    let harness = Harness::with_options(options).map_err(|e| e.message)?;
    let (handle, resumed) = resolve_session(&harness, &run, &cwd)?;
    if let (Some(selection), false) = (&run.agent, resumed) {
        handle
            .bind_agent_profile(&selection.name, selection.file.as_deref())
            .map_err(|e| e.message)?;
    }
    if let Some(model) = run.model.as_deref() {
        handle.set_model_override(Some(model.to_string()));
    }
    // Print mode never interrupts for approvals: transient Never-Ask (`yolo`)
    // for this run only — no durable note is written.
    handle
        .set_permission_transient("yolo")
        .map_err(|e| e.message)?;
    let config = omnicode_config::read_file(&home.join("config.toml"))
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let manager = session_task_manager(&handle, &config);
    let mut writer = PromptWriter::new(run.output_format);
    writer.write_version(env!("CARGO_PKG_VERSION"));

    let mut exit_code = 0u8;
    let mut failure: Option<String> = None;
    match parse_headless_goal(&run.text) {
        Err(message) => failure = Some(message),
        Ok(Some(goal)) => match run_goal(&handle, &mut writer, goal) {
            Ok(code) => exit_code = code,
            Err(message) => failure = Some(message),
        },
        Ok(None) => {
            let prompt_text = match &schema {
                Some(schema) => format!(
                    "{}\n\nRespond with a single JSON value that conforms to this JSON Schema. Do not wrap it in prose or code fences.\n{}",
                    run.text,
                    serde_json::to_string(schema).map_err(|e| e.to_string())?
                ),
                None => run.text.clone(),
            };
            match handle.prompt(&prompt_text) {
                Err(error) => failure = Some(error.message),
                Ok(turn) => {
                    writer.write_turn(&turn);
                    let validation = match &schema {
                        Some(schema) => {
                            json_schema::validate_output(schema, &writer.assistant_text())
                                .map(|_| ())
                        }
                        None => Ok(()),
                    };
                    if let Err(error) = validation {
                        failure = Some(format!("Output does not match --json-schema: {error}"));
                    } else {
                        let background = config.background.resolve(true);
                        let started = Instant::now();
                        let mut triggered = 0u64;
                        'policy: loop {
                            match background.print_background_mode {
                                PrintBackgroundMode::Exit => break,
                                PrintBackgroundMode::Drain => {
                                    if manager.active_count() == 0 {
                                        break;
                                    }
                                    let elapsed = started.elapsed();
                                    let ceiling =
                                        Duration::from_millis(background.print_wait_ceiling_ms);
                                    if elapsed >= ceiling {
                                        break;
                                    }
                                    let wait_ms = (ceiling - elapsed).as_millis().min(1000) as u64;
                                    let _ = manager.wait_for(wait_ms.max(1), None);
                                }
                                PrintBackgroundMode::Steer => {
                                    if triggered >= background.print_max_turns {
                                        break;
                                    }
                                    let elapsed = started.elapsed();
                                    let ceiling =
                                        Duration::from_millis(background.print_wait_ceiling_ms);
                                    if elapsed >= ceiling {
                                        break;
                                    }
                                    let mut terminal = manager.take_unreported_terminal();
                                    if terminal.is_empty() {
                                        if manager.active_count() == 0 {
                                            break;
                                        }
                                        let wait_ms =
                                            (ceiling - elapsed).as_millis().min(1000) as u64;
                                        let _ = manager.wait_for(wait_ms.max(1), None);
                                        terminal = manager.take_unreported_terminal();
                                    }
                                    if terminal.is_empty() {
                                        if manager.active_count() == 0 {
                                            break;
                                        }
                                        continue;
                                    }
                                    let message = terminal
                                        .iter()
                                        .map(build_task_notification)
                                        .collect::<Vec<_>>()
                                        .join("\n\n");
                                    match handle.prompt(&message) {
                                        Ok(turn) => {
                                            writer.write_turn(&turn);
                                            triggered += 1;
                                        }
                                        Err(err) => {
                                            eprintln!("error: {}", err.message);
                                            break 'policy;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    writer.finish();
    if failure.is_none() {
        let session_id = handle.id();
        writer.write_resume_hint(&session_id);
    }
    let background = config.background.resolve(true);
    if !background.keep_alive_on_exit {
        manager.shutdown();
    }
    let _ = handle.end_session();
    match failure {
        Some(message) => Err(message),
        None => Ok(exit_code),
    }
}

/// Resume `--session`/`-r`, continue the latest session for `cwd` with
/// `--continue`, or start a fresh session.
fn resolve_session(
    harness: &Harness,
    run: &PromptRun,
    cwd: &Path,
) -> Result<(SessionHandle, bool), String> {
    if let Some(id) = run.session.as_deref() {
        let handle = harness
            .get_session(id)
            .map_err(|_| format!("Session \"{id}\" not found."))?;
        return Ok((handle, true));
    }
    if run.continue_last {
        let sessions = harness.list_sessions().map_err(|e| e.message)?;
        let target = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
        let previous = sessions
            .into_iter()
            .filter(|meta| {
                if meta.work_dir.trim().is_empty() {
                    return false;
                }
                let dir = PathBuf::from(&meta.work_dir);
                std::fs::canonicalize(&dir).unwrap_or(dir) == target
            })
            .max_by(|a, b| a.updated_at.cmp(&b.updated_at));
        if let Some(meta) = previous {
            let handle = harness.get_session(&meta.id).map_err(|e| e.message)?;
            return Ok((handle, true));
        }
        eprintln!(
            "No sessions to continue under \"{}\"; starting a fresh session.",
            cwd.display()
        );
    }
    let title = format!("prompt: {}", run.text.chars().take(40).collect::<String>());
    let handle = harness
        .create_session_in(&title, &cwd.display().to_string())
        .map_err(|e| e.message)?;
    Ok((handle, false))
}

/// Parsed `/goal` create command (old headless goal-create parsing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadlessGoal {
    pub objective: String,
    pub replace: bool,
}

/// `/goal <objective>` and `/goal replace <objective>` enter headless goal
/// mode; malformed create commands error; other `/goal` subcommands fall
/// through as normal prompts.
pub fn parse_headless_goal(prompt: &str) -> Result<Option<HeadlessGoal>, String> {
    let trimmed = prompt.trim();
    let Some(rest) = trimmed.strip_prefix("/goal") else {
        return Ok(None);
    };
    if !rest.is_empty() && !rest.chars().next().is_some_and(char::is_whitespace) {
        return Ok(None);
    }
    match parse_goal_command(rest.trim_start()) {
        ParsedGoalCommand::Create { objective, replace } => {
            Ok(Some(HeadlessGoal { objective, replace }))
        }
        ParsedGoalCommand::Error { message, .. } => Err(message),
        _ => Ok(None),
    }
}

/// Run a headless goal: create the goal, run turns (continuing while the goal
/// stays active), print the summary and map the final status to an exit code.
fn run_goal(
    handle: &SessionHandle,
    writer: &mut PromptWriter,
    goal: HeadlessGoal,
) -> Result<u8, String> {
    handle
        .create_goal(&goal.objective, None, goal.replace)
        .map_err(|e| e.message)?;
    let mut next_prompt = goal.objective.clone();
    let mut continuation_turns = 0u32;
    loop {
        let turn = handle.prompt(&next_prompt).map_err(|e| e.message)?;
        writer.write_turn(&turn);
        let Some(state) = handle.goal().map_err(|e| e.message)? else {
            break;
        };
        if state.status != GoalStatus::Active {
            break;
        }
        continuation_turns += 1;
        if continuation_turns > MAX_GOAL_CONTINUATION_TURNS {
            let _ = handle.pause_goal(Some("goal turn limit reached"));
            break;
        }
        next_prompt = GOAL_CONTINUATION_PROMPT.to_string();
    }
    let state = handle.goal().map_err(|e| e.message)?;
    writer.write_goal_summary(state.as_ref());
    Ok(goal_exit_code(state.as_ref().map(|goal| goal.status)))
}

/// Goal exit codes in print mode: 0 complete (or absent), 3 blocked, 6 paused.
pub fn goal_exit_code(status: Option<GoalStatus>) -> u8 {
    match status {
        Some(GoalStatus::Blocked) => 3,
        Some(GoalStatus::Paused) => 6,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_goal_create_commands_and_falls_through_for_other_goal_commands() {
        assert_eq!(
            parse_headless_goal("/goal Ship feature X").unwrap(),
            Some(HeadlessGoal {
                objective: "Ship feature X".into(),
                replace: false
            })
        );
        assert_eq!(
            parse_headless_goal("  /goal replace Ship feature Y ").unwrap(),
            Some(HeadlessGoal {
                objective: "Ship feature Y".into(),
                replace: true
            })
        );
        assert_eq!(parse_headless_goal("/goalkeeper wins").unwrap(), None);
        assert_eq!(parse_headless_goal("/goal status").unwrap(), None);
        assert_eq!(parse_headless_goal("hello").unwrap(), None);
        assert!(parse_headless_goal("/goal next Ship it").unwrap().is_none());
        assert!(parse_headless_goal("/goal   ").unwrap().is_none());
    }

    #[test]
    fn maps_goal_statuses_to_exit_codes() {
        assert_eq!(goal_exit_code(Some(GoalStatus::Complete)), 0);
        assert_eq!(goal_exit_code(Some(GoalStatus::Blocked)), 3);
        assert_eq!(goal_exit_code(Some(GoalStatus::Paused)), 6);
        assert_eq!(goal_exit_code(Some(GoalStatus::Active)), 0);
        assert_eq!(goal_exit_code(None), 0);
    }
}
