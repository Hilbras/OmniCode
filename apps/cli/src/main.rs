//! `omnicode` CLI (M0): thin entry over the session store.
//! Subcommands: version, doctor, session create/list/show/replay/search/fork/undo/export/import/rebuild.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use omnicode_sdk::{MAIN_AGENT, SessionStore};
use serde::Serialize;

mod agent_select;
mod cli_args;
mod prompt;
mod sdk_cmd;
mod session_compact;
mod tui_launch;
use agent_select::resolve_agent_selection;
use prompt::run_prompt;
use sdk_cmd::SdkCmd;
use tui_launch::run_tui;

#[derive(Parser, Debug)]
#[command(
    name = "omnicode",
    version,
    about = "OmniCode — local-first agent runtime"
)]
struct Cli {
    /// Override the OmniCode home directory (default: ~/.omnicode or $OMNICODE_HOME).
    #[arg(long, global = true)]
    home: Option<PathBuf>,
    /// Working directory for the TUI (default: current directory).
    #[arg(long, global = true)]
    cwd: Option<PathBuf>,
    /// Resume a session for the TUI. With an id: resume it. Without an id
    /// (bare `--resume`): open the session picker. Alias: -S (and --session before a subcommand).
    #[arg(long, short = 'r', short_alias = 'S', num_args = 0..=1, default_missing_value = "", global = true)]
    resume: Option<String>,
    /// Continue the most recent session for the working directory (TUI).
    #[arg(long = "continue", short = 'c', global = true)]
    continue_last: bool,
    /// Agent profile to start a new session with (cannot combine with --session/--continue).
    #[arg(long, global = true)]
    agent: Option<String>,
    /// Agent Markdown file for a new session (cannot combine with --agent/--session/--continue).
    #[arg(long = "agent-file", global = true)]
    agent_file: Option<PathBuf>,
    /// Subcommand; with none, opens the interactive terminal UI.
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Print version + protocol info.
    Version,
    /// Check the local environment and store health.
    Doctor,
    /// Session operations.
    Session {
        #[command(subcommand)]
        cmd: SessionCmd,
    },
    /// Builtin tool catalog.
    Tools {
        #[command(subcommand)]
        cmd: ToolsCmd,
    },
    /// Skills catalog.
    Skills {
        #[command(subcommand)]
        cmd: SkillsCmd,
    },
    /// SDK contract + stdio JSON-RPC server.
    Sdk {
        #[command(subcommand)]
        cmd: SdkCmd,
    },
    /// Run one headless prompt turn against the configured provider.
    Prompt {
        /// Prompt text.
        text: String,
        /// Model alias (`provider/model`); defaults to config.toml.
        #[arg(long)]
        model: Option<String>,
        /// Session id to continue (default: new session).
        #[arg(long)]
        session: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum ToolsCmd {
    /// List builtin tools.
    List,
}

#[derive(Subcommand, Debug)]
enum SkillsCmd {
    /// List skills discovered from user + project roots.
    List {
        /// Directory to search (default: current directory)
        #[arg(long, default_value = ".")]
        cwd: PathBuf,
    },
    /// Print the prompt catalog block for discovered skills.
    Prompt {
        #[arg(long, default_value = ".")]
        cwd: PathBuf,
        #[arg(long, default_value_t = 6000)]
        budget: usize,
    },
}

#[derive(Subcommand, Debug)]
enum SessionCmd {
    /// Create a new session.
    Create {
        #[arg(long, default_value = "New session")]
        title: String,
    },
    /// List sessions.
    List,
    /// Show session metadata and projected state.
    Show { id: String },
    /// Replay a session's wire log.
    Replay {
        id: String,
        #[arg(long)]
        upto: Option<u64>,
    },
    /// Search indexed event payloads.
    Search {
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Rename a session.
    Rename { id: String, title: String },
    /// Fork a session.
    Fork {
        id: String,
        #[arg(long)]
        at: Option<u64>,
    },
    /// Undo the last turn.
    Undo { id: String },
    /// Export a session as JSON.
    Export { id: String },
    /// Import a session from a JSON file.
    Import { file: PathBuf },
    /// Rebuild the SQLite index from wire logs.
    RebuildIndex,
    /// Compact a session's context (`here [N]`, focus text, --preview, --aggressive).
    Compact {
        id: String,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

fn home_path(cli: &Cli) -> PathBuf {
    if let Some(h) = &cli.home {
        return h.clone();
    }
    if let Ok(env) = std::env::var("OMNICODE_HOME")
        && !env.trim().is_empty()
    {
        return PathBuf::from(env);
    }
    let base = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join(".omnicode")
}

fn print_json<T: Serialize>(value: &T) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn run(cli: Cli) -> Result<(), String> {
    let home = home_path(&cli);
    let cwd_hint = cli
        .cwd
        .clone()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let selection = resolve_agent_selection(
        cli.agent.as_deref(),
        cli.agent_file.as_deref(),
        cli.resume.as_deref(),
        cli.continue_last,
        &cwd_hint,
    )?;
    let store = || SessionStore::open(&home).map_err(|e| e.to_string());
    let Some(command) = &cli.command else {
        return run_tui(
            &home,
            cli.cwd.clone(),
            cli.resume.as_deref(),
            cli.continue_last,
            selection.as_ref(),
        );
    };
    match command {
        Commands::Version => {
            println!(
                "omnicode {} (protocol {}, wire {})",
                env!("CARGO_PKG_VERSION"),
                omnicode_protocol::PROTOCOL_VERSION,
                omnicode_protocol::WIRE_VERSION
            );
            Ok(())
        }
        Commands::Doctor => {
            println!("home: {}", home.display());
            let store = store()?;
            let sessions = store.list().map_err(|e| e.to_string())?;
            println!("sessions: {}", sessions.len());
            println!("fts5: {}", store.index().has_fts());
            println!(
                "events: {}",
                store.index().event_count().map_err(|e| e.to_string())?
            );
            let cfg = omnicode_config::read_file(&home.join("config.toml"))
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            println!(
                "config: provider={} mode={:?} sandbox={}",
                cfg.model.provider, cfg.permissions.mode, cfg.sandbox.enabled
            );
            Ok(())
        }
        Commands::Session { cmd } => {
            let store = store()?;
            match cmd {
                SessionCmd::Create { title } => {
                    let meta = store.create(title).map_err(|e| e.to_string())?;
                    print_json(&meta)
                }
                SessionCmd::List => {
                    for m in store.list().map_err(|e| e.to_string())? {
                        println!("{}\t{}\t{}", m.id, m.updated_at, m.title);
                    }
                    Ok(())
                }
                SessionCmd::Show { id } => {
                    let meta = store.open_session(id).map_err(|e| e.to_string())?;
                    let state = store
                        .replay(id, MAIN_AGENT, None)
                        .map_err(|e| e.to_string())?;
                    print_json(&meta)?;
                    println!(
                        "events={} turn={} pending_approvals={}",
                        state.events,
                        state.turn,
                        state.pending_approvals.len()
                    );
                    Ok(())
                }
                SessionCmd::Replay { id, upto } => {
                    let state = store
                        .replay(id, MAIN_AGENT, *upto)
                        .map_err(|e| e.to_string())?;
                    print_json(&state)
                }
                SessionCmd::Search { query, limit } => {
                    let hits = store
                        .index()
                        .search_events(query, *limit)
                        .map_err(|e| e.to_string())?;
                    for r in hits {
                        println!("{}\t{}\t{}\t{}", r.session_id, r.seq, r.kind, r.payload);
                    }
                    Ok(())
                }
                SessionCmd::Rename { id, title } => {
                    print_json(&store.rename(id, title).map_err(|e| e.to_string())?)
                }
                SessionCmd::Fork { id, at } => {
                    print_json(&store.fork(id, *at).map_err(|e| e.to_string())?)
                }
                SessionCmd::Undo { id } => {
                    let seq = store.undo(id).map_err(|e| e.to_string())?;
                    println!("undo marker at seq {seq}");
                    Ok(())
                }
                SessionCmd::Export { id } => {
                    print_json(&store.export(id).map_err(|e| e.to_string())?)
                }
                SessionCmd::Import { file } => {
                    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
                    let doc: serde_json::Value =
                        serde_json::from_str(&text).map_err(|e| e.to_string())?;
                    print_json(&store.import(&doc).map_err(|e| e.to_string())?)
                }
                SessionCmd::RebuildIndex => {
                    let n = store.rebuild_index().map_err(|e| e.to_string())?;
                    println!("indexed {n} events");
                    Ok(())
                }
                SessionCmd::Compact { id, args } => {
                    session_compact::run(&home, cwd_hint.clone(), id, args)
                }
            }
        }
        Commands::Tools { cmd } => match cmd {
            ToolsCmd::List => {
                let registry = omnicode_sdk::tools::builtins::registry();
                for e in registry.list() {
                    println!(
                        "{}\t{}\t{}",
                        e.meta.name,
                        if e.meta.read_only { "ro" } else { "rw" },
                        e.meta.description
                    );
                }
                Ok(())
            }
        },
        Commands::Skills { cmd } => {
            let cwd = match cmd {
                SkillsCmd::List { cwd } | SkillsCmd::Prompt { cwd, .. } => cwd.clone(),
            };
            let roots = omnicode_sdk::skills::default_roots(&home, &cwd, &[]);
            let found = omnicode_sdk::skills::discover(&roots).map_err(|e| e.to_string())?;
            let catalog = omnicode_sdk::skills::Catalog::new(found.skills);
            match cmd {
                SkillsCmd::List { .. } => {
                    for s in catalog.list() {
                        println!(
                            "{}\t{}\t{}\t{}",
                            s.name,
                            match s.source {
                                omnicode_sdk::skills::SkillSource::User => "user",
                                omnicode_sdk::skills::SkillSource::Project => "project",
                                omnicode_sdk::skills::SkillSource::Plugin => "plugin",
                                omnicode_sdk::skills::SkillSource::Extra => "extra",
                                omnicode_sdk::skills::SkillSource::Builtin => "builtin",
                            },
                            match s.trust {
                                omnicode_sdk::skills::Trust::Trusted => "trusted",
                                omnicode_sdk::skills::Trust::Untrusted => "untrusted",
                            },
                            s.path.display()
                        );
                    }
                    if !found.ambiguous.is_empty() {
                        eprintln!("ambiguous skills (refused):");
                        for (name, paths) in &found.ambiguous {
                            eprintln!(
                                "  {name}: {}",
                                paths
                                    .iter()
                                    .map(|p| p.display().to_string())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            );
                        }
                    }
                    Ok(())
                }
                SkillsCmd::Prompt { budget, .. } => {
                    print!("{}", catalog.prompt_block(*budget));
                    Ok(())
                }
            }
        }
        Commands::Prompt {
            text,
            model,
            session,
        } => run_prompt(
            &home,
            cli.cwd.clone(),
            text,
            model.as_deref(),
            session.as_deref(),
            selection.as_ref(),
        ),
        Commands::Sdk { cmd } => sdk_cmd::run(cmd, &home),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse_from(cli_args::normalize_args(std::env::args_os()));
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if err != "not a TTY" {
                eprintln!("error: {err}");
            }
            ExitCode::FAILURE
        }
    }
}
