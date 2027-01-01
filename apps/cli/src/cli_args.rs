//! Session subcommand argument definitions (spec 0025b / 0027a).

use std::path::PathBuf;

use clap::Subcommand;

#[derive(Subcommand, Debug)]
pub enum SessionCmd {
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
    /// Search session transcripts (prompts, assistant replies, tool outputs).
    Search {
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        since: Option<String>,
        #[arg(long)]
        until: Option<String>,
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
    /// Export a session as a ZIP archive with a hash manifest.
    ExportZip {
        id: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        include_blobs: bool,
        #[arg(long)]
        no_include_global_log: bool,
        #[arg(long)]
        encrypt: bool,
    },
    /// Export a debug ZIP with redacted config, logs and environment summary.
    ExportDebug {
        id: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        no_include_global_log: bool,
    },
    /// Import a session ZIP archive (encrypted archives use OMNICODE_EXPORT_PASSWORD).
    ImportZip {
        file: PathBuf,
        #[arg(long)]
        force: bool,
    },
    /// Export a portable session transfer document (JSON).
    TransferExport {
        id: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        sanitize: bool,
    },
    /// Import a transfer as a new session, or apply/merge it into an existing session.
    TransferImport {
        file: PathBuf,
        #[arg(long)]
        target: Option<String>,
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        force: bool,
    },
    /// Revert a session to a plan/turn boundary (staged snapshot, file restore, diff).
    Revert {
        id: String,
        #[arg(long)]
        turn: Option<u64>,
        #[arg(long)]
        no_files: bool,
        #[arg(long)]
        force: bool,
    },
    /// Rebuild the SQLite index from wire logs.
    RebuildIndex,
    /// Compact a session's context (`here [N]`, focus text, --preview, --aggressive).
    Compact {
        id: String,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}
