//! Configuration, preference and status slash commands (spec 0028a):
//! `/settings`, `/experiments`, `/editor`, `/secondary-model`, `/reload`,
//! `/reload-tui`, `/connectors` and `/feedback`.

use crate::app::{App, TranscriptKind};
use crate::pages::Page;
use crate::pages::connectors::ConnectorsPage;
use crate::pages::editor::EditorPage;
use crate::pages::experiments::ExperimentsPage;
use crate::pages::settings::SettingsPage;
use crate::theme::Palette;
use crate::tui_prefs;

impl App {
    /// `/settings` — configuration + `tui.toml` overview.
    pub(crate) fn handle_settings_command(&mut self) {
        self.page = Some(Page::Settings(SettingsPage::new(&self.state)));
    }

    /// `/experiments` — toggle experimental feature flags.
    pub(crate) fn handle_experiments_command(&mut self) {
        self.page = Some(Page::Experiments(ExperimentsPage::new(&self.state)));
    }

    /// `/connectors` — read-only connection/connector status.
    pub(crate) fn handle_connectors_command(&mut self) {
        self.page = Some(Page::Connectors(ConnectorsPage::new(&self.state)));
    }

    /// `/editor [command]` — open the external editor on the current draft, or
    /// show the resolved editor page.
    pub(crate) fn handle_editor_command(&mut self, args: &str) {
        let command = args.trim();
        if command.is_empty() {
            self.page = Some(Page::Editor(EditorPage::new(&self.state, &self.draft)));
            return;
        }
        match crate::editor_launch::edit_text(command, &self.draft) {
            Ok(text) => {
                self.draft = text;
                self.cursor = self.draft.len();
                self.slash_matches.clear();
                self.completion_selected = 0;
                self.add_transcript(
                    TranscriptKind::Notice,
                    format!("Edited input in {command}."),
                );
            }
            Err(err) => self.add_transcript(TranscriptKind::Error, format!("Editor failed: {err}")),
        }
    }

    /// `/secondary-model [list|clear|<alias>]` — view or set the default
    /// subagent model (`[secondary_model] default_model`).
    pub(crate) fn handle_secondary_model_command(&mut self, args: &str) {
        let trimmed = args.trim();
        let section = &self.state.config.secondary_model;
        let aliases: Vec<String> = section.models.keys().cloned().collect();
        let available = if aliases.is_empty() {
            "none".to_string()
        } else {
            aliases.join(", ")
        };
        if trimmed.is_empty() {
            let current = section
                .default_model
                .clone()
                .unwrap_or_else(|| "not set".into());
            self.add_transcript(
                TranscriptKind::Info,
                format!("Secondary model: {current}\nAvailable: {available}"),
            );
            return;
        }
        if trimmed.eq_ignore_ascii_case("list") {
            if aliases.is_empty() {
                self.add_transcript(
                    TranscriptKind::Info,
                    "No secondary models configured. Add [secondary_model.models.<alias>] in config.toml.",
                );
            } else {
                let default = section.default_model.clone();
                let lines: Vec<String> = aliases
                    .iter()
                    .map(|alias| {
                        let entry = &section.models[alias];
                        let mut line = format!("  {alias}: {}/{}", entry.provider, entry.model);
                        if let Some(effort) = entry.effort.as_deref() {
                            line.push_str(&format!(" (effort {effort})"));
                        }
                        if default.as_deref() == Some(alias.as_str()) {
                            line.push_str(" ← default");
                        }
                        line
                    })
                    .collect();
                self.add_transcript(TranscriptKind::Info, lines.join("\n"));
            }
            return;
        }
        if trimmed.eq_ignore_ascii_case("clear") {
            self.state.config.secondary_model.default_model = None;
            self.state.save_config();
            self.add_transcript(TranscriptKind::Notice, "Secondary model default cleared.");
            return;
        }
        if !self
            .state
            .config
            .secondary_model
            .models
            .contains_key(trimmed)
        {
            self.add_transcript(
                TranscriptKind::Error,
                format!("Unknown secondary model: {trimmed}. Configured: {available}."),
            );
            return;
        }
        self.state.config.secondary_model.default_model = Some(trimmed.to_string());
        self.state.save_config();
        self.add_transcript(
            TranscriptKind::Notice,
            format!("Secondary model set to {trimmed}."),
        );
    }

    /// `/reload` — re-read `config.toml`, `mcp.json` and `tui.toml`.
    pub(crate) fn handle_reload_command(&mut self) {
        let config = match omnicode_config::read_file(&self.state.home.join("config.toml")) {
            Ok(config) => config.unwrap_or_default(),
            Err(error) => {
                self.add_transcript(TranscriptKind::Error, format!("Reload failed: {error}"));
                return;
            }
        };
        self.state.model_alias = config.model.model.clone();
        self.state.thinking_effort = config.model.effort.clone();
        self.state.permission_mode = config.permissions.mode;
        self.state.plan_mode = config.permissions.default_plan_mode;
        self.state.config = config;
        self.state.servers = crate::state::load_servers(&self.state.home.join("mcp.json"));
        self.state.refresh_context_window();
        if let Ok(prefs) = tui_prefs::load(&self.state.home)
            && let Some(theme) = prefs.theme.as_deref()
        {
            let _ = self.apply_theme_name(theme);
        }
        self.add_transcript(TranscriptKind::Notice, "Reloaded configuration.");
    }

    /// `/reload-tui` — re-read `tui.toml` and apply the theme.
    pub(crate) fn handle_reload_tui_command(&mut self) {
        match tui_prefs::load(&self.state.home) {
            Ok(prefs) => {
                if let Some(theme) = prefs.theme.as_deref()
                    && let Err(err) = self.apply_theme_name(theme)
                {
                    self.add_transcript(TranscriptKind::Error, err);
                    return;
                }
                self.add_transcript(
                    TranscriptKind::Notice,
                    format!("Reloaded TUI preferences (theme: {}).", self.state.theme),
                );
            }
            Err(err) => self.add_transcript(TranscriptKind::Error, err),
        }
    }

    /// Apply a named theme (`dark`, `light` or `custom` from `<home>/themes/custom.toml`).
    pub(crate) fn apply_theme_name(&mut self, name: &str) -> Result<(), String> {
        match name.trim() {
            "dark" => {
                self.state.theme = "dark".into();
                self.palette = Palette::dark();
                Ok(())
            }
            "light" => {
                self.state.theme = "light".into();
                self.palette = Palette::light();
                Ok(())
            }
            "custom" => {
                let palette = crate::custom_theme::load(&self.state.home)?;
                self.state.theme = "custom".into();
                self.palette = palette;
                Ok(())
            }
            other => Err(format!(
                "Unknown theme: {other} (use dark, light or custom)."
            )),
        }
    }

    /// `/theme [dark|light|custom]` — switch the palette and persist `tui.toml`.
    pub(crate) fn handle_theme_command(&mut self, args: &str) {
        let trimmed = args.trim();
        let next = if trimmed.is_empty() {
            if self.state.theme == "dark" {
                "light".to_string()
            } else {
                "dark".to_string()
            }
        } else {
            trimmed.to_string()
        };
        if !matches!(next.as_str(), "dark" | "light" | "custom") {
            self.add_transcript(
                TranscriptKind::Error,
                format!("Unknown theme: {next} (use dark, light or custom)."),
            );
            return;
        }
        if let Err(error) = self.apply_theme_name(&next) {
            self.add_transcript(TranscriptKind::Error, error);
            return;
        }
        let mut prefs = tui_prefs::load(&self.state.home).unwrap_or_default();
        prefs.theme = Some(next.clone());
        if let Err(error) = tui_prefs::save(&self.state.home, &prefs) {
            self.add_transcript(
                TranscriptKind::Error,
                format!("Cannot save tui.toml: {error}"),
            );
            return;
        }
        self.add_transcript(TranscriptKind::Notice, format!("Theme: {next}"));
    }

    /// `/custom-theme [edit|reset]` — create/load `<home>/themes/custom.toml`
    /// and select the custom theme.
    pub(crate) fn handle_custom_theme_command(&mut self, args: &str) {
        let sub = args.trim();
        if sub.eq_ignore_ascii_case("reset") {
            match crate::custom_theme::write_template(&self.state.home) {
                Ok(path) => {
                    if let Err(error) = self.select_custom_theme() {
                        self.add_transcript(TranscriptKind::Error, error);
                        return;
                    }
                    self.add_transcript(
                        TranscriptKind::Notice,
                        format!("Custom theme reset at {}.", path.display()),
                    );
                }
                Err(error) => self.add_transcript(
                    TranscriptKind::Error,
                    format!("Cannot write custom theme: {error}"),
                ),
            }
            return;
        }
        if sub.eq_ignore_ascii_case("edit") {
            let path = match crate::custom_theme::ensure_template(&self.state.home) {
                Ok(path) => path,
                Err(error) => {
                    self.add_transcript(
                        TranscriptKind::Error,
                        format!("Cannot write custom theme: {error}"),
                    );
                    return;
                }
            };
            let prefs = tui_prefs::load(&self.state.home).unwrap_or_default();
            let Some(editor) = crate::editor_launch::resolve_editor(&prefs, None) else {
                self.add_transcript(
                    TranscriptKind::Error,
                    "No editor configured. Set editor in tui.toml, $VISUAL or $EDITOR, or use /editor <command>.",
                );
                return;
            };
            let initial = std::fs::read_to_string(&path).unwrap_or_default();
            match crate::editor_launch::edit_text(&editor, &initial) {
                Ok(text) => {
                    if let Err(error) = std::fs::write(&path, text) {
                        self.add_transcript(
                            TranscriptKind::Error,
                            format!("Cannot write {}: {error}", path.display()),
                        );
                        return;
                    }
                    if let Err(error) = self.select_custom_theme() {
                        self.add_transcript(TranscriptKind::Error, error);
                        return;
                    }
                    self.add_transcript(
                        TranscriptKind::Notice,
                        format!("Custom theme updated at {}.", path.display()),
                    );
                }
                Err(error) => {
                    self.add_transcript(TranscriptKind::Error, format!("Editor failed: {error}"))
                }
            }
            return;
        }
        let path = match crate::custom_theme::ensure_template(&self.state.home) {
            Ok(path) => path,
            Err(error) => {
                self.add_transcript(
                    TranscriptKind::Error,
                    format!("Cannot write custom theme: {error}"),
                );
                return;
            }
        };
        match self.select_custom_theme() {
            Ok(()) => self.add_transcript(
                TranscriptKind::Notice,
                format!("Custom theme loaded from {}.", path.display()),
            ),
            Err(error) => self.add_transcript(TranscriptKind::Error, error),
        }
    }

    fn select_custom_theme(&mut self) -> Result<(), String> {
        self.apply_theme_name("custom")?;
        let mut prefs = tui_prefs::load(&self.state.home).unwrap_or_default();
        prefs.theme = Some("custom".into());
        tui_prefs::save(&self.state.home, &prefs)
    }

    /// `/feedback [message]` — show the issue tracker or save a feedback draft.
    pub(crate) fn handle_feedback_command(&mut self, args: &str) {
        const ISSUES_URL: &str = "https://github.com/Hilbras/OmniCode/issues";
        let message = args.trim();
        if message.is_empty() {
            self.add_transcript(
                TranscriptKind::Info,
                format!(
                    "Report bugs and request features at {ISSUES_URL}\nInclude the session id, reproduction steps and OmniCode version (/version)."
                ),
            );
            return;
        }
        let dir = self.state.home.join("feedback");
        if let Err(error) = std::fs::create_dir_all(&dir) {
            self.add_transcript(
                TranscriptKind::Error,
                format!("Cannot create feedback directory: {error}"),
            );
            return;
        }
        let path = dir.join(format!("feedback-{}.md", crate::goal_ops::now_ms()));
        let session = self
            .state
            .session_id
            .clone()
            .unwrap_or_else(|| "none".into());
        let body = format!(
            "# Feedback\n\n{}\n\n- Version: omnicode {}\n- Session: {session}\n- Workspace: {}\n- Area: {}\n",
            message,
            self.state.version,
            self.state.work_dir.display(),
            std::env::consts::OS
        );
        match std::fs::write(&path, body) {
            Ok(()) => self.add_transcript(
                TranscriptKind::Notice,
                format!(
                    "Saved feedback draft to {}. Submit it at {ISSUES_URL}.",
                    path.display()
                ),
            ),
            Err(error) => self.add_transcript(
                TranscriptKind::Error,
                format!("Cannot write feedback draft: {error}"),
            ),
        }
    }
}
