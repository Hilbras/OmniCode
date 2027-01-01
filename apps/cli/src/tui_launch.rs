//! Interactive TUI launch (TTY check + delegate to omnicode-tui).

use std::path::{Path, PathBuf};

use crate::agent_select::AgentSelection;

/// Root CLI flag overrides applied to the TUI start (spec 0027b).
#[derive(Debug, Clone, Default)]
pub struct TuiLaunch {
    pub model: Option<String>,
    pub permission_mode: Option<omnicode_config::PermissionMode>,
    pub plan_mode: Option<bool>,
    pub skills_dirs: Vec<PathBuf>,
    pub add_dirs: Vec<PathBuf>,
}

pub fn run_tui(
    home: &Path,
    cwd: Option<PathBuf>,
    resume: Option<&str>,
    continue_last: bool,
    agent: Option<&AgentSelection>,
    launch: TuiLaunch,
) -> Result<(), String> {
    let work_dir = match cwd {
        Some(dir) => dir,
        None => {
            std::env::current_dir().map_err(|e| format!("cannot read current directory: {e}"))?
        }
    };
    if !std::io::IsTerminal::is_terminal(&std::io::stdin())
        || !std::io::IsTerminal::is_terminal(&std::io::stdout())
    {
        eprintln!("omnicode: the interactive TUI needs a terminal (stdin/stdout is not a TTY).");
        eprintln!("Use `omnicode --help` for subcommands, or run inside a terminal.");
        return Err("not a TTY".into());
    }
    let agent_profile = agent.map(|selection| (selection.name.clone(), selection.file.clone()));
    omnicode_tui::run_with_launch_options(
        home.to_path_buf(),
        work_dir,
        resume,
        continue_last,
        agent_profile,
        omnicode_tui::TuiLaunchOptions {
            model: launch.model,
            permission_mode: launch.permission_mode,
            plan_mode: launch.plan_mode,
            skills_dirs: launch.skills_dirs,
            additional_dirs: launch.add_dirs,
        },
    )
    .map_err(|e| e.to_string())
}
