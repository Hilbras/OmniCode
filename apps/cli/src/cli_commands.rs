//! CLI command and flag definitions (clap), split from `main.rs` so the
//! dispatch entry stays small while the parity subcommand surface grows
//! (spec 0027a).

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::auth_cmd::AuthCmd;
use crate::cli_args::SessionCmd;
use crate::daemon_cmd::DaemonCmd;
use crate::mcp_cmd::McpCmd;
use crate::provider_args::ProviderCmd;
use crate::sdk_cmd::SdkCmd;

#[derive(Parser, Debug)]
#[command(
    name = "omnicode",
    version,
    about = "OmniCode — local-first agent runtime"
)]
pub(crate) struct Cli {
    /// Override the OmniCode home directory (default: ~/.omnicode or $OMNICODE_HOME).
    #[arg(long, global = true)]
    pub(crate) home: Option<PathBuf>,
    /// Working directory for the TUI (default: current directory).
    #[arg(long, global = true)]
    pub(crate) cwd: Option<PathBuf>,
    /// Resume a session. With an id: resume it. Without an id: open the
    /// session picker.
    #[arg(long = "session", short = 'S', num_args = 0..=1, default_missing_value = "")]
    pub(crate) session: Option<String>,
    /// Hidden alias of --session (old `-r/--resume` spelling).
    #[arg(long = "resume", short = 'r', num_args = 0..=1, default_missing_value = "", hide = true, conflicts_with = "session")]
    pub(crate) resume_hidden: Option<String>,
    /// Continue the most recent session for the working directory.
    #[arg(long = "continue", short = 'c')]
    pub(crate) continue_last: bool,
    /// Model alias for this invocation (`-p` prompt mode or the TUI start).
    #[arg(short = 'm', long)]
    pub(crate) model: Option<String>,
    /// Run one prompt non-interactively and print the response (prompt mode).
    #[arg(short = 'p', long)]
    pub(crate) prompt: Option<String>,
    /// Prompt output format: text (default) or stream-json.
    #[arg(long = "output-format", value_parser = ["text", "stream-json"])]
    pub(crate) output_format: Option<String>,
    /// Read the prompt from stdin as text or newline-delimited JSON (stream-json).
    #[arg(long = "input-format", value_parser = ["text", "stream-json"])]
    pub(crate) input_format: Option<String>,
    /// Validate the final answer against a JSON Schema file (prompt mode).
    #[arg(long = "json-schema")]
    pub(crate) json_schema: Option<PathBuf>,
    /// Start in Ask When Needed mode: routine edits/commands run automatically;
    /// risky actions, questions and plans still ask.
    #[arg(short = 'y', long)]
    pub(crate) yolo: bool,
    /// Hidden alias of --yolo.
    #[arg(long = "yes", hide = true)]
    pub(crate) yes: bool,
    /// Hidden alias of --yolo.
    #[arg(long = "auto-approve", hide = true)]
    pub(crate) auto_approve: bool,
    /// Start in Never Ask mode: never interrupts you.
    #[arg(long)]
    pub(crate) auto: bool,
    /// Start in plan mode.
    #[arg(long)]
    pub(crate) plan: bool,
    /// Load skills from this directory instead of auto-discovered user and
    /// project directories (repeatable).
    #[arg(long = "skills-dir")]
    pub(crate) skills_dirs: Vec<PathBuf>,
    /// Add an additional workspace directory for this session (repeatable).
    #[arg(long = "add-dir")]
    pub(crate) add_dirs: Vec<PathBuf>,
    /// Agent profile to start a new session with (cannot combine with --session/--continue).
    #[arg(long, global = true)]
    pub(crate) agent: Option<String>,
    /// Agent Markdown file for a new session (cannot combine with --agent/--session/--continue).
    #[arg(long = "agent-file", global = true)]
    pub(crate) agent_file: Option<PathBuf>,
    /// Subcommand; with none, opens the interactive terminal UI.
    #[command(subcommand)]
    pub(crate) command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
pub(crate) enum Commands {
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
    /// Manage MCP servers in mcp.json.
    Mcp {
        #[command(subcommand)]
        cmd: McpCmd,
    },
    /// Manage providers and their credentials (config.toml + credential store).
    Provider {
        #[command(subcommand)]
        cmd: ProviderCmd,
    },
    /// Managed account status and authentication (login/logout/status).
    Auth {
        #[command(subcommand)]
        cmd: AuthCmd,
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
    /// Fork a session (alias of `session fork`).
    Fork {
        /// Session id.
        id: String,
        /// Sequence to fork at (default: latest).
        #[arg(long)]
        at: Option<u64>,
    },
    /// Export a session ZIP archive (or --debug for the redacted debug ZIP).
    Export {
        /// Session id.
        id: String,
        /// Write the redacted debug ZIP instead of the session ZIP.
        #[arg(long, conflicts_with_all = ["include_blobs", "encrypt"])]
        debug: bool,
        /// Output path (default: omnicode-export-<id>-<ms>.zip).
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Overwrite an existing output file.
        #[arg(short = 'y', long = "yes")]
        yes: bool,
        /// Include history blobs in the archive.
        #[arg(long)]
        include_blobs: bool,
        /// Omit the global diagnostic log.
        #[arg(long = "no-include-global-log")]
        no_include_global_log: bool,
        /// Encrypt the archive with OMNICODE_EXPORT_PASSWORD.
        #[arg(long)]
        encrypt: bool,
    },
    /// Import a session ZIP archive, a transfer document or a legacy JSON export.
    Import {
        /// Archive or JSON file.
        file: PathBuf,
        /// Replace an existing session id instead of conflicting.
        #[arg(long)]
        force: bool,
    },
    /// Apply a transfer document into an existing session (merge by seq).
    Apply {
        /// Transfer document (JSON).
        file: PathBuf,
        /// Target session id (default: the transfer's session id).
        #[arg(long)]
        target: Option<String>,
        /// Accepted for parity; apply merges without conflicts.
        #[arg(long)]
        force: bool,
    },
    /// Import a session export and apply transfer documents in one step.
    ImportApply {
        /// Archive or transfer document.
        file: PathBuf,
        /// Target session id for a transfer document.
        #[arg(long)]
        target: Option<String>,
        /// Replace an existing session id when importing an archive.
        #[arg(long)]
        force: bool,
    },
    /// Run the local daemon (advanced; hidden).
    #[command(hide = true)]
    Daemon {
        /// Bind host override (default: `[daemon].host`).
        #[arg(long)]
        host: Option<String>,
        /// Bind port override (default: `[daemon].port`).
        #[arg(long)]
        port: Option<u16>,
        /// Daemon log level (`error|warn|info|debug|trace`; debug/trace also emit startup lines).
        #[arg(long, value_parser = ["error", "warn", "info", "debug", "trace"], default_value = "info")]
        log_level: String,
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
        /// Log level (`error|warn|info|debug|trace`; debug/trace also emit startup lines).
        #[arg(long, value_parser = ["error", "warn", "info", "debug", "trace"], default_value = "info")]
        log_level: String,
    },
    /// Remote-control tunnel (planned W4-12; reports unavailable in this build).
    #[command(alias = "remote")]
    Rc,
    /// ACP host for editor integration (planned W4-07; reports unavailable in this build).
    Acp,
    /// Desktop app launcher (planned W4-01; reports unavailable in this build).
    App,
    /// Desktop app installer (planned W4-01; reports unavailable in this build).
    InstallDesktop,
    /// Migrate from an existing OmniCode install (planned W4-15; reports unavailable in this build).
    Migrate,
    /// Self-update (planned W4 distribution; reports unavailable in this build).
    Upgrade {
        /// Accept without prompting.
        #[arg(short = 'y', long = "yes")]
        yes: bool,
    },
    /// Inspector/visualizer (planned W4-14; reports unavailable in this build).
    Vis,
    /// Notification channels (planned W4; reports unavailable in this build).
    Channels,
}

#[derive(Subcommand, Debug)]
pub(crate) enum ToolsCmd {
    /// List builtin tools.
    List,
}

#[derive(Subcommand, Debug)]
pub(crate) enum SkillsCmd {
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
