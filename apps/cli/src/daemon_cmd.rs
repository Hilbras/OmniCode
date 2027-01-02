//! `omnicode daemon` and `omnicode web`: run the local daemon and open the
//! browser bootstrap URL (`#token=` fragment exchange).

use std::path::{Path, PathBuf};
use std::process::Command;

use omnicode_config::DaemonSection;
use omnicode_daemon::{DaemonError, DaemonOptions, RunningDaemon};

fn daemon_section(
    home: &Path,
    host: Option<&str>,
    port: Option<u16>,
) -> Result<DaemonSection, String> {
    let cfg = omnicode_config::layered::read_layered(home)
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    let mut section = cfg.daemon;
    if let Some(host) = host {
        section.host = host.to_string();
    }
    if let Some(port) = port {
        section.port = port;
    }
    Ok(section)
}

fn print_daemon(daemon: &RunningDaemon) {
    println!("http: {}", daemon.http_url());
    if let Some(socket) = daemon.socket_path() {
        println!("socket: {}", socket.display());
    }
    println!("token_file: {}", daemon.token_file().display());
}

fn browser_disabled(no_open: bool) -> bool {
    if no_open {
        return true;
    }
    matches!(
        std::env::var("OMNICODE_NO_BROWSER").as_deref(),
        Ok("1") | Ok("true") | Ok("TRUE")
    )
}

fn open_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(url);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", ""]).arg(url);
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("could not open browser: {error}"))
}

/// Tooling subcommands of the hidden `omnicode daemon` command.
#[derive(clap::Subcommand, Debug)]
pub enum DaemonCmd {
    /// Write the generated contract files (OpenAPI, AsyncAPI, TS) or check drift.
    #[command(hide = true)]
    Schema {
        /// Output directory (default: specs/daemon).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Compare against the committed files instead of writing.
        #[arg(long)]
        check: bool,
    },
}

/// `omnicode daemon schema [--out DIR] [--check]`: regenerate or drift-check.
pub fn run_schema(out: Option<&Path>, check: bool) -> Result<(), String> {
    let dir = out
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("specs/daemon"));
    let paths = omnicode_daemon::schema::write_or_check(&dir, check)?;
    println!(
        "daemon schema {}: {} file(s) in {}",
        if check { "ok" } else { "written" },
        paths.len(),
        dir.display()
    );
    Ok(())
}

fn debug_line(log_level: &str, message: &str) {
    if matches!(log_level, "debug" | "trace") {
        eprintln!("debug: {message}");
    }
}

/// Hidden `omnicode daemon`: start the daemon and wait for SIGINT/SIGTERM.
pub fn run_daemon(
    home: &Path,
    host: Option<&str>,
    port: Option<u16>,
    log_level: &str,
) -> Result<(), String> {
    let config = daemon_section(home, host, port)?;
    debug_line(
        log_level,
        &format!(
            "starting daemon home={} host={} port={}",
            home.display(),
            config.host,
            config.port
        ),
    );
    let options = DaemonOptions::new(home).with_config(config);
    omnicode_sdk::runtime::block_on(async move {
        let daemon = omnicode_daemon::start(options)
            .await
            .map_err(|error| error.to_string())?;
        println!("log_level: {log_level}");
        print_daemon(&daemon);
        debug_line(log_level, &format!("daemon ready at {}", daemon.http_url()));
        daemon
            .wait_with_signals()
            .await
            .map_err(|error| error.to_string())
    })
}

/// `omnicode web`: attach to the running daemon or start it, then open the
/// browser bootstrap URL. When this command starts the daemon it keeps
/// running until SIGINT/SIGTERM; when attaching it returns immediately.
pub fn run_web(
    home: &Path,
    host: Option<&str>,
    port: Option<u16>,
    no_open: bool,
    log_level: &str,
) -> Result<(), String> {
    let config = daemon_section(home, host, port)?;
    debug_line(
        log_level,
        &format!(
            "starting web host={} port={} home={}",
            config.host,
            config.port,
            home.display()
        ),
    );
    let mut options = DaemonOptions::new(home).with_config(config);
    if let Some(dir) = omnicode_daemon::web::discover_web_dir() {
        options = options.with_web_dir(dir);
    }
    let token_file = home.join(omnicode_daemon::auth::TOKEN_FILE);
    omnicode_sdk::runtime::block_on(async move {
        match omnicode_daemon::start(options).await {
            Ok(daemon) => {
                println!("log_level: {log_level}");
                print_daemon(&daemon);
                let url = daemon.bootstrap_url();
                println!("bootstrap: {url}");
                debug_line(log_level, &format!("bootstrap ready at {url}"));
                if !browser_disabled(no_open)
                    && let Err(error) = open_browser(&url)
                {
                    eprintln!("warning: {error}; open the bootstrap URL above manually");
                }
                daemon
                    .wait_with_signals()
                    .await
                    .map_err(|error| error.to_string())
            }
            Err(DaemonError::AlreadyRunning { address, pid }) => {
                let token = std::fs::read_to_string(&token_file).map_err(|error| {
                    format!(
                        "daemon already running at {address} (pid {pid}) but token file {} is unreadable: {error}",
                        token_file.display()
                    )
                })?;
                let token = token.trim();
                if token.is_empty() {
                    return Err(format!(
                        "daemon already running at {address} (pid {pid}) but {} is empty",
                        token_file.display()
                    ));
                }
                let url = format!("{address}/#token={token}");
                println!("log_level: {log_level}");
                println!("http: {address}");
                println!("token_file: {}", token_file.display());
                println!("bootstrap: {url}");
                debug_line(log_level, "attached to the running daemon");
                if !browser_disabled(no_open)
                    && let Err(error) = open_browser(&url)
                {
                    eprintln!("warning: {error}; open the bootstrap URL above manually");
                }
                Ok(())
            }
            Err(error) => Err(error.to_string()),
        }
    })
}
