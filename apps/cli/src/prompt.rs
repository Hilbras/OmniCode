//! Headless `omnicode prompt` command, including print-mode background loops
//! (`exit|drain|steer`, wait ceiling, max triggered turns) — spec 0020b.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use omnicode_config::PrintBackgroundMode;
use omnicode_sdk::task_runtime::{notify::build_task_notification, session_task_manager};
use omnicode_sdk::tools::TaskPort;
use omnicode_sdk::{Harness, Turn};

use crate::agent_select::AgentSelection;

pub fn run_prompt(
    home: &Path,
    cwd: Option<PathBuf>,
    text: &str,
    model: Option<&str>,
    session: Option<&str>,
    agent: Option<&AgentSelection>,
) -> Result<(), String> {
    let cwd = cwd.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let trusted = omnicode_tui::trust_store::is_trusted(home, &cwd);
    let mut options = omnicode_sdk::harness::HarnessOptions::new(home)
        .with_cwd(&cwd)
        .with_trusted(trusted)
        .with_print_mode(true);
    options.skills_enabled = true;
    let harness = Harness::with_options(options).map_err(|e| e.message)?;
    let handle = match session {
        Some(id) => harness.get_session(id).map_err(|e| e.message)?,
        None => harness
            .create_session_in(
                &format!("prompt: {}", text.chars().take(40).collect::<String>()),
                &cwd.display().to_string(),
            )
            .map_err(|e| e.message)?,
    };
    if let (Some(selection), None) = (agent, session) {
        handle
            .bind_agent_profile(&selection.name, selection.file.as_deref())
            .map_err(|e| e.message)?;
    }
    if let Some(model) = model {
        handle.set_model_override(Some(model.to_string()));
    }
    let config = omnicode_config::read_file(&home.join("config.toml"))
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let manager = session_task_manager(&handle, &config);
    let turn = handle.prompt(text).map_err(|e| e.message)?;
    println!("session: {}", turn.session_id);
    print_turn(&turn);
    let background = config.background.resolve(true);
    let started = Instant::now();
    let mut triggered = 0u64;
    loop {
        match background.print_background_mode {
            PrintBackgroundMode::Exit => break,
            PrintBackgroundMode::Drain => {
                if manager.active_count() == 0 {
                    break;
                }
                let elapsed = started.elapsed();
                let ceiling = Duration::from_millis(background.print_wait_ceiling_ms);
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
                let ceiling = Duration::from_millis(background.print_wait_ceiling_ms);
                if elapsed >= ceiling {
                    break;
                }
                let mut terminal = manager.take_unreported_terminal();
                if terminal.is_empty() {
                    if manager.active_count() == 0 {
                        break;
                    }
                    let wait_ms = (ceiling - elapsed).as_millis().min(1000) as u64;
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
                        print_turn(&turn);
                        triggered += 1;
                    }
                    Err(err) => {
                        eprintln!("error: {}", err.message);
                        break;
                    }
                }
            }
        }
    }
    if !background.keep_alive_on_exit {
        manager.shutdown();
    }
    let _ = handle.end_session();
    Ok(())
}

fn print_turn(turn: &Turn) {
    for event in &turn.events {
        match event.kind.as_str() {
            "assistant_message" => {
                if let Some(body) = event.payload.get("text").and_then(|v| v.as_str())
                    && !body.trim().is_empty()
                {
                    println!("{body}");
                }
            }
            "tool_call" => {
                if let Some(calls) = event.payload.get("calls").and_then(|v| v.as_array()) {
                    for call in calls {
                        let name = call.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                        let args = call.get("args").cloned().unwrap_or_default();
                        println!("→ {name} {args}");
                    }
                }
            }
            "tool_result" => {
                let name = event
                    .payload
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("tool");
                let output = event
                    .payload
                    .get("output")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                println!("{name}: {output}");
            }
            "note" => {
                if let Some(error) = event.payload.get("error").and_then(|v| v.as_str()) {
                    eprintln!("error: {error}");
                }
            }
            _ => {}
        }
    }
    println!("seq: {}", turn.seq);
}
