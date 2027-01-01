//! Slash command dispatch (kept out of `app.rs` for size).

use crate::app::{App, TranscriptKind};
use crate::commands::find;
use crate::pages::model::ModelPage;
use crate::pages::permission;
use crate::pages::providers::ProvidersPage;
use crate::pages::skills::SkillsPage;
use crate::pages::subagents::SubagentsPage;
use crate::pages::tasks::TasksPage;
use crate::pages::{Page, help::HelpPage, mcp::McpPage};
use crate::theme::Palette;

impl App {
    /// Dispatch `/name args` from the editor.
    pub fn dispatch_slash(&mut self, raw: &str) {
        let trimmed = raw.trim();
        let without = trimmed.strip_prefix('/').unwrap_or(trimmed);
        let mut parts = without.splitn(2, char::is_whitespace);
        let name = parts.next().unwrap_or("");
        let args = parts.next().unwrap_or("").trim();
        if let Some(skill_name) = name.strip_prefix("skill:") {
            self.dispatch_skill_explicit(skill_name, args);
            return;
        }
        if crate::builtin_skills::is_sub_skill_dotted(name) {
            self.dispatch_skill_explicit(name, args);
            return;
        }
        let Some(cmd) = find(name) else {
            if name.contains(':') && self.dispatch_plugin_command(name, args) {
                return;
            }
            if self.try_dispatch_skill(name, args) {
                return;
            }
            self.add_transcript(
                TranscriptKind::Error,
                format!("Unknown command: /{name}. Type /help for commands."),
            );
            return;
        };
        // Old idle-only availability: block while streaming or compacting and
        // give the rejected command line back to the editor.
        if is_idle_only_command(cmd.name, args) {
            let busy = if self.is_turn_active() {
                Some("streaming")
            } else if self.is_compacting() {
                Some("compacting")
            } else {
                None
            };
            if let Some(reason) = busy {
                let message = if reason == "streaming" {
                    format!(
                        "Cannot /{} while streaming — press Esc or Ctrl-C first.",
                        cmd.name
                    )
                } else {
                    format!(
                        "Cannot /{} while compacting — wait for compaction to finish first.",
                        cmd.name
                    )
                };
                self.add_transcript(TranscriptKind::Error, format!("Error: {message}"));
                // Restore the rejected command line with completion closed.
                self.draft = trimmed.to_string();
                self.cursor = self.draft.len();
                self.slash_matches.clear();
                self.completion_selected = 0;
                return;
            }
        }
        match cmd.name {
            "help" => self.page = Some(Page::Help(HelpPage::new())),
            "yolo" => {
                self.page = Some(Page::Permission(permission::yolo_picker(
                    self.state.permission_mode,
                )))
            }
            "auto" => {
                self.page = Some(Page::Permission(permission::auto_picker(
                    self.state.permission_mode,
                )))
            }
            "permission" => {
                self.page = Some(Page::Permission(permission::current_picker(
                    self.state.permission_mode,
                )))
            }
            "model" => {
                let selected = if args.is_empty() {
                    None
                } else {
                    Some(args.to_string())
                };
                self.page = Some(Page::Model(ModelPage::new(&self.state, selected)));
            }
            "effort" | "thinking" => {
                if args.is_empty() {
                    self.add_transcript(
                        TranscriptKind::Info,
                        format!("Thinking effort: {}", self.state.thinking_effort),
                    );
                } else {
                    self.state.thinking_effort = args.to_string();
                    self.state.save_config();
                    self.add_transcript(TranscriptKind::Notice, format!("Thinking effort: {args}"));
                }
            }
            "provider" | "providers" => {
                self.page = Some(Page::Providers(ProvidersPage::new(&self.state)));
            }
            "mcp" => self.page = Some(Page::Mcp(McpPage::new(&self.state))),
            "skills" => {
                let rows = self.state.skill_rows();
                self.page = Some(Page::Skills(SkillsPage::new(rows)));
            }
            "subagents" => {
                let rows = self.state.subagent_rows();
                self.page = Some(Page::Subagents(SubagentsPage::new(rows)));
            }
            "memory" => self.handle_memory_command(args),
            "plugins" => self.handle_plugins_command(args),
            "tasks" => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                let rows = crate::task_rows::task_rows(
                    &self.state.home,
                    self.state.session_id.as_deref(),
                    now,
                );
                let cards: Vec<crate::transcript::SubagentCard> = self
                    .transcript
                    .iter()
                    .filter_map(|item| match &item.kind {
                        TranscriptKind::Subagent(card) => Some(card.clone()),
                        _ => None,
                    })
                    .collect();
                let schedule = crate::schedule_rows::schedule_rows(
                    &self.state.home,
                    self.state.session_id.as_deref(),
                    now,
                );
                self.page = Some(Page::Tasks(Box::new(TasksPage::with_schedule(
                    rows, cards, schedule,
                ))));
            }
            "tools" => {
                let registry = omnicode_sdk::tools::builtins::registry();
                let mut lines = Vec::new();
                for e in registry.list() {
                    lines.push(format!("{}  —  {}", e.meta.name, e.meta.description));
                }
                self.add_transcript(TranscriptKind::Info, lines.join("\n"));
            }
            "sessions" | "resume" => self.open_sessions_picker(),
            "title" | "rename" => self.handle_title_command(args),
            "fork" => self.handle_fork_command(),
            "plan" => self.handle_plan_command(args),
            "swarm" => self.handle_swarm_command(args),
            "tower" => self.handle_tower_command(args),
            "context" => self.handle_context_command(args),
            "goal" => self.handle_goal_command(args),
            "usage" => self.handle_usage_command(),
            "compact" => self.handle_compact_command(args),
            "undo" => self.handle_undo_command(args),
            "restore" => self.handle_restore_command(args),
            "add-dir" => self.handle_add_dir_command(args),
            "btw" => self.handle_btw_command(args),
            "status" => {
                let report = crate::status_panel::StatusReport::from_state(&self.state, None);
                self.add_transcript(TranscriptKind::Status(Box::new(report)), String::new());
            }
            "new" | "clear" => {
                if self.is_turn_active() {
                    self.add_transcript(
                        TranscriptKind::Notice,
                        "A turn is running — cancel it before starting a new session.",
                    );
                } else {
                    self.transcript.clear();
                    self.clear_queue();
                    self.clear_todos();
                    self.scroll_to_bottom();
                    self.state.session_id = None;
                    self.state.context_tokens = 0;
                    self.add_transcript(TranscriptKind::Info, "Started a fresh session.");
                }
            }
            "theme" => {
                let next = if args.is_empty() {
                    if self.state.theme == "dark" {
                        "light"
                    } else {
                        "dark"
                    }
                } else {
                    args
                };
                if next == "dark" || next == "light" {
                    self.state.theme = next.to_string();
                    self.palette = if next == "light" {
                        Palette::light()
                    } else {
                        Palette::dark()
                    };
                    self.add_transcript(TranscriptKind::Notice, format!("Theme: {next}"));
                } else {
                    self.add_transcript(
                        TranscriptKind::Error,
                        format!("Unknown theme: {next} (use dark or light)."),
                    );
                }
            }
            "version" => {
                self.add_transcript(
                    TranscriptKind::Info,
                    format!("omnicode {}", self.state.version),
                );
            }
            "login" => self.handle_login_command(args),
            "logout" => self.handle_logout_command(),
            "settings" | "config" => self.handle_settings_command(),
            "experiments" | "experimental" => self.handle_experiments_command(),
            "editor" => self.handle_editor_command(args),
            "secondary-model" | "subagent-model" => self.handle_secondary_model_command(args),
            "reload" => self.handle_reload_command(),
            "reload-tui" => self.handle_reload_tui_command(),
            "init" => self.handle_init_command(),
            "export-md" | "export" => self.handle_export_md_command(args),
            "export-debug-zip" => self.handle_export_debug_zip_command(args),
            "copy" => self.handle_copy_command(args),
            "web" => self.handle_web_command(args),
            "remote-control" | "rc" => self.handle_remote_control_command(),
            "desktop" | "install-desktop" => self.handle_desktop_command(),
            "connectors" => self.handle_connectors_command(),
            "feedback" | "bug" => self.handle_feedback_command(args),
            "mcp-config"
            | "custom-theme"
            | "update-config"
            | "check-omnicode-docs"
            | "import-from-cc-codex" => self.dispatch_skill_explicit(cmd.name, args),
            "sub-skill" => {
                let mut parts = args.splitn(2, char::is_whitespace);
                let first = parts.next().unwrap_or("");
                let rest = parts.next().unwrap_or("").trim();
                if matches!(first, "review" | "consolidate") {
                    self.dispatch_skill_explicit(&format!("sub-skill.{first}"), rest);
                } else {
                    self.dispatch_skill_explicit("sub-skill", args);
                }
            }
            "exit" | "quit" => self.exit = true,
            _ => self.add_transcript(
                TranscriptKind::Info,
                format!("Command /{} is not wired in this TUI build.", cmd.name),
            ),
        }
    }
}

/// Commands that mutate session/context state and therefore wait while a
/// compaction runs (old `resolveSlashCommandAvailability` idle-only set).
fn is_idle_only_command(name: &str, args: &str) -> bool {
    match name {
        "new" | "clear" | "sessions" | "resume" | "fork" | "undo" | "swarm" => true,
        "plan" => args.trim().eq_ignore_ascii_case("clear"),
        _ => false,
    }
}
