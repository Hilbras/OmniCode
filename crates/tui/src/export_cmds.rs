//! Export, clipboard, web, init and planned-feature slash commands (spec 0028a).

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use omnicode_sdk::{ExportOptions, MAIN_AGENT};

use crate::app::{App, TranscriptKind};

pub const INIT_PROMPT: &str = "Please analyze this codebase and create an AGENTS.md file for it. Include the repository layout, build/test/lint commands, coding conventions and project-specific guidance. If an AGENTS.md already exists, update it instead of overwriting unrelated content.";

impl App {
    /// `/init` — generate `AGENTS.md` through an agent turn.
    pub(crate) fn handle_init_command(&mut self) {
        let path = self.state.work_dir.join("AGENTS.md");
        if path.exists() {
            self.add_transcript(TranscriptKind::Info, "AGENTS.md already exists.");
            return;
        }
        self.add_transcript(TranscriptKind::Notice, "Generating AGENTS.md...");
        self.submit_user_prompt(INIT_PROMPT);
    }

    /// `/export-md [path]` — export the session transcript as Markdown.
    pub(crate) fn handle_export_md_command(&mut self, args: &str) {
        let Some(session_id) = self.state.session_id.clone() else {
            self.add_transcript(TranscriptKind::Error, "No active session to export.");
            return;
        };
        let Some(store) = self.state.store() else {
            self.add_transcript(TranscriptKind::Error, "Cannot open the session store.");
            return;
        };
        let records = match store.records(&session_id, MAIN_AGENT) {
            Ok(records) => records
                .into_iter()
                .map(|record| (record.kind, record.payload))
                .collect::<Vec<_>>(),
            Err(error) => {
                self.add_transcript(TranscriptKind::Error, format!("Export failed: {error}"));
                return;
            }
        };
        let title = store
            .open_session(&session_id)
            .map(|meta| meta.title)
            .unwrap_or_else(|_| session_id.clone());
        let markdown = render_markdown(&title, &session_id, &records);
        let path = export_path(
            &self.state.work_dir,
            args,
            &format!("omnicode-{}.md", short_id(&session_id)),
        );
        match write_export(&path, &markdown) {
            Ok(()) => self.add_transcript(
                TranscriptKind::Notice,
                format!("Exported Markdown to {}", path.display()),
            ),
            Err(error) => {
                self.add_transcript(TranscriptKind::Error, format!("Export failed: {error}"))
            }
        }
    }

    /// `/export-debug-zip [path]` — export a redacted debug ZIP archive.
    pub(crate) fn handle_export_debug_zip_command(&mut self, args: &str) {
        let Some(session_id) = self.state.session_id.clone() else {
            self.add_transcript(TranscriptKind::Error, "No active session to export.");
            return;
        };
        let Some(store) = self.state.store() else {
            self.add_transcript(TranscriptKind::Error, "Cannot open the session store.");
            return;
        };
        let default_name = format!(
            "omnicode-debug-{}-{}.zip",
            short_id(&session_id),
            crate::goal_ops::now_ms()
        );
        let path = export_path(&self.state.work_dir, args, &default_name);
        let options = ExportOptions {
            output: path.clone(),
            include_blobs: true,
            include_global_log: true,
            password: None,
        };
        match omnicode_sdk::export_debug_zip(&store, &session_id, &options) {
            Ok(result) => self.add_transcript(
                TranscriptKind::Notice,
                format!("Exported debug ZIP to {}", result.path.display()),
            ),
            Err(error) => {
                self.add_transcript(TranscriptKind::Error, format!("Export failed: {error}"))
            }
        }
    }

    /// `/copy [last|all]` — copy the last (or all) assistant response using the
    /// terminal OSC 52 clipboard sequence.
    pub(crate) fn handle_copy_command(&mut self, args: &str) {
        let all = args.trim().eq_ignore_ascii_case("all");
        let text = self.copy_text(all);
        if text.trim().is_empty() {
            self.add_transcript(TranscriptKind::Info, "Nothing to copy.");
            return;
        }
        if std::io::stdout().is_terminal() {
            let sequence = osc52_copy_sequence(&text);
            let _ = std::io::stdout().write_all(sequence.as_bytes());
            let _ = std::io::stdout().flush();
        }
        self.add_transcript(TranscriptKind::Notice, "Copied to clipboard.");
    }

    fn copy_text(&self, all: bool) -> String {
        let mut messages: Vec<String> = self
            .transcript
            .iter()
            .filter(|item| item.kind == TranscriptKind::Assistant)
            .map(|item| item.text.clone())
            .filter(|text| !text.trim().is_empty())
            .collect();
        if messages.is_empty()
            && let Some(session_id) = self.state.session_id.as_deref()
            && let Some(store) = self.state.store()
            && let Ok(records) = store.records(session_id, MAIN_AGENT)
        {
            messages = records
                .into_iter()
                .filter(|event| event.kind == "assistant_message")
                .filter_map(|event| {
                    event
                        .payload
                        .get("text")
                        .and_then(|value| value.as_str())
                        .map(str::to_string)
                })
                .filter(|text| !text.trim().is_empty())
                .collect();
        }
        if all {
            messages.join("\n\n")
        } else {
            messages.pop().unwrap_or_default()
        }
    }

    /// `/web [--no-open]` — open the web UI for a running daemon.
    pub(crate) fn handle_web_command(&mut self, args: &str) {
        let no_open = args.split_whitespace().any(|token| token == "--no-open")
            || matches!(
                std::env::var("OMNICODE_NO_BROWSER").as_deref(),
                Ok("1") | Ok("true") | Ok("TRUE")
            );
        let url = match daemon_bootstrap_url(&self.state.home) {
            Ok(Some(url)) => url,
            Ok(None) => {
                self.add_transcript(
                    TranscriptKind::Error,
                    "The web daemon is not running. Start it with `omnicode web`.",
                );
                return;
            }
            Err(error) => {
                self.add_transcript(TranscriptKind::Error, error);
                return;
            }
        };
        if no_open {
            self.add_transcript(TranscriptKind::Notice, format!("Web UI: {url}"));
            return;
        }
        match open_browser(&url) {
            Ok(()) => self.add_transcript(
                TranscriptKind::Notice,
                format!("Opened web UI in browser: {url}"),
            ),
            Err(error) => self.add_transcript(
                TranscriptKind::Error,
                format!("{error}; open {url} manually"),
            ),
        }
    }

    /// `/remote-control` / `/rc` — planned Wave 4 feature.
    pub(crate) fn handle_remote_control_command(&mut self) {
        self.add_transcript(
            TranscriptKind::Error,
            "Remote control is not available in this build yet: remote-control tunnel is planned for W4-12.",
        );
    }

    /// `/desktop` / `/install-desktop` — planned Wave 4 feature.
    pub(crate) fn handle_desktop_command(&mut self) {
        self.add_transcript(
            TranscriptKind::Error,
            "The desktop app is not available in this build yet: native desktop app is planned for W4-01.",
        );
    }
}

fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

fn export_path(work_dir: &Path, args: &str, default_name: &str) -> PathBuf {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return work_dir.join(default_name);
    }
    let path = PathBuf::from(trimmed);
    if path.is_absolute() {
        path
    } else {
        work_dir.join(path)
    }
}

fn write_export(path: &Path, body: &str) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(path, body).map_err(|error| error.to_string())
}

fn render_markdown(
    title: &str,
    session_id: &str,
    records: &[(String, serde_json::Value)],
) -> String {
    let mut out = format!(
        "# {title}\n\n- Session: {session_id}\n- Exported: {} ms\n",
        crate::goal_ops::now_ms()
    );
    for (kind, payload) in records {
        match kind.as_str() {
            "prompt_submitted" => {
                if payload.get("hidden").and_then(|value| value.as_bool()) == Some(true) {
                    continue;
                }
                if let Some(text) = payload.get("text").and_then(|value| value.as_str())
                    && !text.trim().is_empty()
                {
                    out.push_str(&format!("\n## User\n\n{}\n", text.trim()));
                }
            }
            "assistant_message" => {
                if let Some(text) = payload.get("text").and_then(|value| value.as_str())
                    && !text.trim().is_empty()
                {
                    out.push_str(&format!("\n## Assistant\n\n{}\n", text.trim()));
                }
            }
            _ => {}
        }
    }
    out
}

/// Base64-encode `text` and wrap it in the OSC 52 clipboard sequence.
pub fn osc52_copy_sequence(text: &str) -> String {
    format!("\x1b]52;c;{}\x07", base64_encode(text.as_bytes()))
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn daemon_bootstrap_url(home: &Path) -> Result<Option<String>, String> {
    let info_path = home.join("daemon.pid");
    let text = match std::fs::read_to_string(&info_path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "Cannot read daemon info {}: {error}",
                info_path.display()
            ));
        }
    };
    let info: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("Invalid daemon info {}: {error}", info_path.display()))?;
    let Some(http) = info.get("http").and_then(|value| value.as_str()) else {
        return Err(format!(
            "Invalid daemon info {}: missing http address",
            info_path.display()
        ));
    };
    let token = std::fs::read_to_string(home.join("daemon.token"))
        .unwrap_or_default()
        .trim()
        .to_string();
    if token.is_empty() {
        Ok(Some(http.to_string()))
    } else {
        Ok(Some(format!("{http}/#token={token}")))
    }
}

fn open_browser(url: &str) -> Result<(), String> {
    let result = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else if cfg!(windows) {
        std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(url)
            .spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    result
        .map(|_| ())
        .map_err(|error| format!("could not open browser: {error}"))
}
