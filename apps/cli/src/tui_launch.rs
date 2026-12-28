//! Interactive TUI launch (TTY check + delegate to omnicode-tui).

use std::path::{Path, PathBuf};

use crate::agent_select::AgentSelection;

pub fn run_tui(
    home: &Path,
    cwd: Option<PathBuf>,
    resume: Option<&str>,
    continue_last: bool,
    agent: Option<&AgentSelection>,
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
    omnicode_tui::run_with_agent_profile(
        home.to_path_buf(),
        work_dir,
        resume,
        continue_last,
        agent_profile,
    )
    .map_err(|e| e.to_string())
}
