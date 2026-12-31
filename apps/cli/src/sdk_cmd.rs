//! `omnicode sdk ...` subcommands: schema, stdio server, prompt-surface.

use std::path::{Path, PathBuf};

use clap::Subcommand;
use omnicode_sdk::Harness;
use omnicode_sdk::channel::{Dispatcher, StdioChannel};

#[derive(Subcommand, Debug)]
pub enum SdkCmd {
    /// Write the JSON Schema + TypeScript contract (or --check for drift).
    Schema {
        /// Output directory (default: specs/sdk)
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        check: bool,
    },
    /// Serve SDK JSON-RPC over stdio until EOF.
    Serve,
    /// Render or drift-check prompt-surface fixtures (internal).
    #[command(hide = true)]
    PromptSurface {
        /// Fixture output directory (default: specs/prompt-surface)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Check committed fixtures instead of writing them.
        #[arg(long)]
        check: bool,
    },
}

pub fn run(cmd: &SdkCmd, home: &Path) -> Result<(), String> {
    match cmd {
        SdkCmd::Schema { out, check } => {
            let dir = out.clone().unwrap_or_else(|| PathBuf::from("specs/sdk"));
            omnicode_sdk::schema::write_or_check(&dir, *check)?;
            println!(
                "sdk schema {}: {}",
                if *check { "ok" } else { "written" },
                dir.display()
            );
            Ok(())
        }
        SdkCmd::Serve => {
            let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            let cwd = std::env::current_dir().unwrap_or_default();
            let trusted = omnicode_tui::trust_store::is_trusted(home, &cwd);
            let harness = std::sync::Arc::new(
                Harness::with_options(
                    omnicode_sdk::harness::HarnessOptions::new(home)
                        .with_cwd(&cwd)
                        .with_trusted(trusted),
                )
                .map_err(|e| e.to_string())?,
            );
            let dispatcher = std::sync::Arc::new(Dispatcher::new(harness));
            let mut channel = StdioChannel::new();
            rt.block_on(channel.serve_stdio(dispatcher))
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        SdkCmd::PromptSurface { out, check } => {
            let dir = out
                .clone()
                .unwrap_or_else(|| PathBuf::from("specs/prompt-surface"));
            let message = omnicode_sdk::prompt_surface::write_or_check(&dir, *check)?;
            println!("{message}");
            Ok(())
        }
    }
}
