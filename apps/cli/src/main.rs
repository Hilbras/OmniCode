//! `omnicode` CLI entry: parse, validate root flags, dispatch, exit code
//! (spec 0027a/0027b). Command definitions live in `cli_commands.rs`; each
//! command group owns a module and stays thin.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use omnicode_sdk::SessionStore;
use serde::Serialize;

mod agent_select;
mod auth_cmd;
mod cli_args;
mod cli_commands;
mod cli_options;
mod daemon_cmd;
mod json_schema;
mod mcp_cmd;
mod mcp_edit;
mod prompt;
mod prompt_output;
mod provider_args;
mod provider_cmd;
mod sdk_cmd;
mod session_archive;
mod session_cmd;
mod session_compact;
mod session_ops;
mod session_search;
mod stub_cmd;
mod tui_launch;

use agent_select::resolve_agent_selection;
use cli_commands::{Cli, Commands, SkillsCmd, ToolsCmd};
use daemon_cmd::DaemonCmd;
use prompt_output::OutputFormat;
use tui_launch::run_tui;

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

fn done(result: Result<(), String>) -> Result<u8, String> {
    result.map(|()| 0)
}

fn run(cli: Cli) -> Result<u8, String> {
    let home = home_path(&cli);
    let cwd_hint = cli
        .cwd
        .clone()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let root = cli_options::validate(&cli, &|name| std::env::var(name).ok())?;
    let selection = resolve_agent_selection(
        cli.agent.as_deref(),
        cli.agent_file.as_deref(),
        root.session.as_deref(),
        root.continue_last,
        &cwd_hint,
    )?;
    let store = || SessionStore::open(&home).map_err(|e| e.to_string());

    let Some(command) = &cli.command else {
        if root.prompt_mode {
            let text = match (&root.prompt, root.input_format) {
                (Some(prompt), _) => prompt.clone(),
                (None, Some(format)) => cli_options::read_prompt_input(format)?,
                (None, None) => return Err("Prompt mode requires -p or --input-format.".into()),
            };
            return prompt::run_prompt(
                &home,
                cli.cwd.clone(),
                prompt::PromptRun {
                    text,
                    model: root.model.clone(),
                    session: root.session.clone().filter(|session| !session.is_empty()),
                    continue_last: root.continue_last,
                    agent: selection,
                    output_format: root.output_format,
                    json_schema: root.json_schema.clone(),
                    skills_dirs: root.skills_dirs.clone(),
                    add_dirs: root.add_dirs.clone(),
                },
            );
        }
        // Old CLI naming: `--yolo` = Ask When Needed (our `Auto`),
        // `--auto` = Never Ask (our `Yolo`).
        let permission_mode = if root.auto {
            Some(omnicode_config::PermissionMode::Yolo)
        } else if root.yolo {
            Some(omnicode_config::PermissionMode::Auto)
        } else {
            None
        };
        return run_tui(
            &home,
            cli.cwd.clone(),
            root.session.as_deref(),
            root.continue_last,
            selection.as_ref(),
            tui_launch::TuiLaunch {
                model: root.model.clone(),
                permission_mode,
                plan_mode: root.plan.then_some(true),
                skills_dirs: root.skills_dirs.clone(),
                add_dirs: root.add_dirs.clone(),
            },
        )
        .map(|()| 0);
    };

    match command {
        Commands::Version => {
            println!(
                "omnicode {} (protocol {}, wire {})",
                env!("CARGO_PKG_VERSION"),
                omnicode_protocol::PROTOCOL_VERSION,
                omnicode_protocol::WIRE_VERSION
            );
            Ok(0)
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
            Ok(0)
        }
        Commands::Session { cmd } => {
            let store = store()?;
            done(session_cmd::run(&home, &cwd_hint, &store, cmd))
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
                Ok(0)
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
                    Ok(0)
                }
                SkillsCmd::Prompt { budget, .. } => {
                    print!("{}", catalog.prompt_block(*budget));
                    Ok(0)
                }
            }
        }
        Commands::Prompt {
            text,
            model,
            session,
        } => prompt::run_prompt(
            &home,
            cli.cwd.clone(),
            prompt::PromptRun {
                text: text.clone(),
                model: model.clone().or_else(|| root.model.clone()),
                session: session.clone(),
                continue_last: false,
                agent: selection,
                output_format: OutputFormat::Text,
                json_schema: None,
                skills_dirs: root.skills_dirs.clone(),
                add_dirs: root.add_dirs.clone(),
            },
        ),
        Commands::Sdk { cmd } => done(sdk_cmd::run(cmd, &home)),
        Commands::Mcp { cmd } => done(mcp_cmd::run(cmd.clone(), &home)),
        Commands::Provider { cmd } => done(provider_cmd::run(cmd, &home)),
        Commands::Auth { cmd } => done(auth_cmd::run(cmd, &home)),
        Commands::Login { region, api_key } => done(auth_cmd::run_login(
            &home,
            region.as_deref(),
            api_key.as_deref(),
        )),
        Commands::Logout => done(auth_cmd::run_logout(&home)),
        Commands::Fork { id, at } => {
            let store = store()?;
            done(session_ops::fork(&store, id, *at))
        }
        Commands::Export {
            id,
            debug,
            output,
            yes,
            include_blobs,
            no_include_global_log,
            encrypt,
        } => {
            let store = store()?;
            done(session_ops::export(
                &store,
                id,
                session_ops::ExportArgs {
                    debug: *debug,
                    output: output.clone(),
                    yes: *yes,
                    include_blobs: *include_blobs,
                    no_include_global_log: *no_include_global_log,
                    encrypt: *encrypt,
                },
            ))
        }
        Commands::Import { file, force } => {
            let store = store()?;
            done(session_ops::import(&store, file, *force))
        }
        Commands::Apply {
            file,
            target,
            force,
        } => {
            let store = store()?;
            done(session_ops::apply(&store, file, target.as_deref(), *force))
        }
        Commands::ImportApply {
            file,
            target,
            force,
        } => {
            let store = store()?;
            done(session_ops::import_apply(
                &store,
                file,
                target.as_deref(),
                *force,
            ))
        }
        Commands::Daemon {
            host,
            port,
            log_level,
            cmd,
        } => match cmd {
            Some(DaemonCmd::Schema { out, check }) => {
                done(daemon_cmd::run_schema(out.as_deref(), *check))
            }
            None => done(daemon_cmd::run_daemon(
                &home,
                host.as_deref(),
                *port,
                log_level,
            )),
        },
        Commands::Web {
            host,
            port,
            no_open,
            log_level,
        } => done(daemon_cmd::run_web(
            &home,
            host.as_deref(),
            *port,
            *no_open,
            log_level,
        )),
        Commands::Rc => done(stub_cmd::unavailable(
            "rc",
            "remote-control tunnel",
            "W4-12",
        )),
        Commands::Acp => done(stub_cmd::unavailable("acp", "ACP host", "W4-07")),
        Commands::App => done(stub_cmd::unavailable(
            "app",
            "desktop app launcher",
            "W4-01",
        )),
        Commands::InstallDesktop => done(stub_cmd::unavailable(
            "install-desktop",
            "desktop app installer",
            "W4-01",
        )),
        Commands::Migrate => done(stub_cmd::unavailable(
            "migrate",
            "migration from an existing OmniCode install",
            "W4-15",
        )),
        Commands::Upgrade { yes: _ } => done(stub_cmd::unavailable(
            "upgrade",
            "self-update",
            "W4 distribution",
        )),
        Commands::Vis => done(stub_cmd::unavailable(
            "vis",
            "inspector/visualizer",
            "W4-14",
        )),
        Commands::Channels => done(stub_cmd::unavailable(
            "channels",
            "notification channels",
            "W4",
        )),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            if err != "not a TTY" {
                eprintln!("error: {err}");
            }
            ExitCode::FAILURE
        }
    }
}
