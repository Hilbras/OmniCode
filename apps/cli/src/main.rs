//! `omnicode` CLI (M0): thin entry over the session store.
//! Subcommands: version, doctor, session create/list/show/replay/search/fork/undo/export/import/rebuild.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use omnicode_sdk::SessionStore;
use serde::Serialize;

mod agent_select;
mod auth_cmd;
mod cli_args;
mod daemon_cmd;
mod mcp_cmd;
mod prompt;
mod sdk_cmd;
mod session_archive;
mod session_cmd;
mod session_compact;
mod session_search;
mod tui_launch;
use agent_select::resolve_agent_selection;
use cli_args::SessionCmd;
use daemon_cmd::DaemonCmd;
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
    /// Manage MCP servers in mcp.json (add/list/remove/test/enable/disable).
    Mcp {
        #[command(subcommand)]
        cmd: mcp_cmd::McpCmd,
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
    /// Authenticate with the managed OmniCode account (device flow or API key).
    Login {
        /// Login region: "mainland-cn" (omnicode.com) or "global" (omnicode.ai).
        #[arg(long)]
        region: Option<String>,
        /// Platform API-key login instead of the OAuth device flow.
        #[arg(long = "api-key")]
        api_key: Option<String>,
    },
    /// Remove the managed OmniCode credential and provider configuration.
    Logout,
    /// Run the local daemon (advanced; hidden).
    #[command(hide = true)]
    Daemon {
        /// Bind host override (default: `[daemon].host`).
        #[arg(long)]
        host: Option<String>,
        /// Bind port override (default: `[daemon].port`).
        #[arg(long)]
        port: Option<u16>,
        /// Daemon tooling subcommands (none runs the daemon).
        #[command(subcommand)]
        cmd: Option<DaemonCmd>,
    },
    /// Start/attach to the local daemon and open the browser UI.
    Web {
        /// Bind host override (default: `[daemon].host`).
        #[arg(long)]
        host: Option<String>,
        /// Bind port override (default: `[daemon].port`).
        #[arg(long)]
        port: Option<u16>,
        /// Print the bootstrap URL without opening a browser.
        #[arg(long = "no-open")]
        no_open: bool,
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
            session_cmd::run(&home, &cwd_hint, &store, cmd)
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
        Commands::Mcp { cmd } => mcp_cmd::run(cmd.clone(), &home),
        Commands::Login { region, api_key } => {
            auth_cmd::run_login(&home, region.as_deref(), api_key.as_deref())
        }
        Commands::Logout => auth_cmd::run_logout(&home),
        Commands::Daemon { host, port, cmd } => match cmd {
            Some(DaemonCmd::Schema { out, check }) => {
                daemon_cmd::run_schema(out.as_deref(), *check)
            }
            None => daemon_cmd::run_daemon(&home, host.as_deref(), *port),
        },
        Commands::Web {
            host,
            port,
            no_open,
        } => daemon_cmd::run_web(&home, host.as_deref(), *port, *no_open),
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
