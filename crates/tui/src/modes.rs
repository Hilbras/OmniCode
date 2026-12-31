//! Mode commands and state transitions: `/plan`, `/swarm`, `/tower`
//! (old `commands/config.ts`, `commands/swarm.ts`, `commands/tower.ts`).

use omnicode_config::PermissionMode;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::{Harness, SessionHandle};

use crate::agent_turn_live::ensure_session;
use crate::app::{App, TranscriptKind};

pub(crate) const TOWER_TEARDOWN_PROMPT: &str = "Tear down the tower: call TowerTeardown and report what it did. It refuses to destroy dirty worktrees unless forced.";
const LLM_NOT_SET_MESSAGE: &str = "LLM not set, send \"/login\" to login";

pub(crate) fn open_handle(app: &mut App) -> Result<SessionHandle, String> {
    let options = HarnessOptions::new(&app.state.home)
        .with_cwd(&app.state.work_dir)
        .with_plan_mode(app.state.plan_mode)
        .with_trusted(app.state.trusted);
    let harness = Harness::with_options(options).map_err(|e| e.message)?;
    ensure_session(app, &harness)
}

impl App {
    /// `/plan [on|off]` / `/plan clear` (old `handlePlanCommand`).
    pub(crate) fn handle_plan_command(&mut self, args: &str) {
        let subcmd = args.trim().to_lowercase();
        if subcmd == "clear" {
            match open_handle(self) {
                Ok(handle) => match handle.clear_plan() {
                    Ok(()) => self.add_transcript(TranscriptKind::Notice, "Plan cleared"),
                    Err(err) => self.add_transcript(
                        TranscriptKind::Error,
                        format!("Error: Failed to clear plan: {}", err.message),
                    ),
                },
                Err(message) => {
                    self.add_transcript(TranscriptKind::Error, format!("Error: {message}"));
                }
            }
            return;
        }
        let enabled = if subcmd.is_empty() {
            !self.state.plan_mode
        } else if subcmd == "on" {
            true
        } else if subcmd == "off" {
            false
        } else {
            self.add_transcript(
                TranscriptKind::Error,
                format!("Error: Unknown plan subcommand: {subcmd}"),
            );
            return;
        };
        if self.state.plan_mode == enabled {
            self.add_transcript(
                TranscriptKind::Notice,
                format!(
                    "Plan mode is already {}",
                    if enabled { "on" } else { "off" }
                ),
            );
            return;
        }
        self.apply_plan_mode(enabled);
    }

    pub(crate) fn apply_plan_mode(&mut self, enabled: bool) {
        self.state.plan_mode = enabled;
        let handle = open_handle(self);
        match handle {
            Ok(handle) => {
                if let Err(err) = handle.set_plan_mode(enabled) {
                    self.state.plan_mode = !enabled;
                    self.add_transcript(
                        TranscriptKind::Error,
                        format!("Error: Failed to set plan mode: {}", err.message),
                    );
                    return;
                }
                if enabled {
                    let path = handle.plan_file_path();
                    self.add_transcript(TranscriptKind::Notice, "Plan mode: ON");
                    self.add_transcript(
                        TranscriptKind::Info,
                        format!("Plan will be created here: {}", path.display()),
                    );
                } else {
                    self.add_transcript(TranscriptKind::Notice, "Plan mode: OFF");
                }
            }
            Err(message) => {
                self.state.plan_mode = !enabled;
                self.add_transcript(
                    TranscriptKind::Error,
                    format!("Error: Failed to set plan mode: {message}"),
                );
            }
        }
    }

    /// Shift+Tab / `/plan` toggle.
    pub(crate) fn toggle_plan_mode(&mut self) {
        if self.state.plan_mode {
            self.apply_plan_mode(false);
        } else {
            self.apply_plan_mode(true);
        }
    }

    /// `/swarm [on|off] | <task>` (old `handleSwarmCommand`).
    pub(crate) fn handle_swarm_command(&mut self, args: &str) {
        let prompt = args.trim();
        let sub = prompt.to_lowercase();
        if sub == "on" || sub == "off" {
            let enabled = sub == "on";
            if enabled && self.state.swarm_mode {
                self.add_transcript(TranscriptKind::Info, "Swarm mode is already on.");
                return;
            }
            if !enabled && !self.state.swarm_mode {
                self.add_transcript(TranscriptKind::Info, "Swarm mode is already off.");
                return;
            }
            if enabled && self.state.permission_mode == PermissionMode::Manual {
                self.page = Some(crate::pages::Page::SwarmStart(
                    crate::pages::swarm_start::SwarmStartPage::new(None, true),
                ));
                return;
            }
            self.apply_swarm_mode(enabled);
            return;
        }
        if prompt.is_empty() {
            if self.state.swarm_mode {
                self.apply_swarm_mode(false);
            } else if self.state.permission_mode == PermissionMode::Manual {
                self.page = Some(crate::pages::Page::SwarmStart(
                    crate::pages::swarm_start::SwarmStartPage::new(None, false),
                ));
            } else {
                self.apply_swarm_mode(true);
            }
            return;
        }
        if self.state.model_alias.trim().is_empty() {
            self.add_transcript(
                TranscriptKind::Error,
                format!("Error: {LLM_NOT_SET_MESSAGE}"),
            );
            return;
        }
        if self.state.permission_mode == PermissionMode::Manual {
            self.page = Some(crate::pages::Page::SwarmStart(
                crate::pages::swarm_start::SwarmStartPage::new(Some(prompt.to_string()), true),
            ));
            return;
        }
        self.start_swarm_task(prompt);
    }

    fn start_swarm_task(&mut self, task: &str) {
        if !self.state.swarm_mode && !self.set_swarm_mode(true, true) {
            return;
        }
        // Old `startSwarmTask` always renders the active marker, even when
        // swarm mode was already on.
        self.add_swarm_marker("Swarm activated", false);
        self.submit_user_prompt(task);
    }

    fn apply_swarm_mode(&mut self, enabled: bool) {
        if enabled && self.state.swarm_mode {
            self.add_transcript(TranscriptKind::Info, "Swarm mode is already on.");
            return;
        }
        if !enabled && !self.state.swarm_mode {
            self.add_transcript(TranscriptKind::Info, "Swarm mode is already off.");
            return;
        }
        // Manual `/swarm on|off` never arms the one-shot task-entry flag.
        if !self.set_swarm_mode(enabled, false) {
            return;
        }
        self.add_swarm_marker(
            if enabled {
                "Swarm activated"
            } else {
                "Swarm deactivated"
            },
            !enabled,
        );
    }

    /// Set swarm mode durably (`swarm_mode_enter/exit`) and update local state.
    /// Returns false (after showing an error) when the session event fails.
    pub(crate) fn set_swarm_mode(&mut self, enabled: bool, task_entry: bool) -> bool {
        let trigger = if task_entry { "task" } else { "manual" };
        match open_handle(self) {
            Ok(handle) => {
                if let Err(err) = handle.set_swarm_mode(enabled, trigger) {
                    self.add_transcript(
                        TranscriptKind::Error,
                        format!(
                            "Error: Failed to {} swarm mode: {}",
                            if enabled { "enable" } else { "disable" },
                            err.message
                        ),
                    );
                    return false;
                }
            }
            Err(message) => {
                self.add_transcript(
                    TranscriptKind::Error,
                    format!(
                        "Error: Failed to {} swarm mode: {message}",
                        if enabled { "enable" } else { "disable" }
                    ),
                );
                return false;
            }
        }
        self.state.swarm_mode = enabled;
        self.swarm_task_entry = enabled && task_entry;
        true
    }

    /// End a one-shot `/swarm <task>` entry after its turn finishes (old
    /// engine auto-exit on `TurnEnded` for the `task` trigger).
    pub(crate) fn finish_swarm_task_entry(&mut self) {
        if !self.swarm_task_entry {
            return;
        }
        self.state.swarm_mode = false;
        self.swarm_task_entry = false;
        // The worker runtime already exits task/tool swarm mode on turn end;
        // this call is idempotent and also covers a UI-side cancellation.
        if let Ok(handle) = open_handle(self) {
            let _ = handle.set_swarm_mode(false, "manual");
        }
        self.add_swarm_marker("Swarm ended", false);
    }

    pub(crate) fn add_swarm_marker(&mut self, label: &str, dim: bool) {
        self.add_transcript(
            TranscriptKind::SwarmMarker {
                label: label.to_string(),
                dim,
            },
            "",
        );
    }

    /// Finish the swarm start permission prompt choice (old
    /// `startSwarmWithPermission` / `applySwarmMode`).
    pub(crate) fn finish_swarm_choice(
        &mut self,
        choice: &str,
        task: Option<String>,
        start_was_on: bool,
    ) {
        let cancel_status = if task.is_some() {
            "Swarm task not started."
        } else {
            "Swarm mode not enabled."
        };
        if choice == "cancel" {
            if let Some(t) = &task {
                self.draft = format!("/swarm {t}");
                self.cursor = self.draft.len();
            } else if start_was_on {
                self.draft = "/swarm on".to_string();
                self.cursor = self.draft.len();
            } else {
                self.draft = "/swarm".to_string();
                self.cursor = self.draft.len();
            }
            self.add_transcript(TranscriptKind::Info, cancel_status);
            return;
        }
        let new_mode = match choice {
            "never_ask" => Some(PermissionMode::Yolo),
            "ask_when_needed" => Some(PermissionMode::Auto),
            _ => None,
        };
        if let Some(mode) = new_mode {
            if !crate::goal_ops::set_permission_for_goal(self, mode) {
                return;
            }
            let (name, desc) = crate::state::permission_copy(mode);
            self.add_transcript(TranscriptKind::Notice, format!("Permission mode: {name}"));
            self.add_transcript(TranscriptKind::Notice, desc);
        }
        match task {
            Some(t) => self.start_swarm_task(&t),
            None => {
                if self.set_swarm_mode(true, false) {
                    self.add_swarm_marker("Swarm activated", false);
                }
            }
        }
    }

    /// `/tower [status|teardown|on|off] | <base-branch>` (old `handleTowerCommand`).
    pub(crate) fn handle_tower_command(&mut self, args: &str) {
        let input = args.trim();
        let sub = input.to_lowercase();
        if sub == "on" {
            self.apply_tower_mode(true, None);
            return;
        }
        if sub == "off" {
            self.apply_tower_mode(false, None);
            return;
        }
        if sub.is_empty() || sub == "status" {
            if let Err(message) = open_handle(self) {
                self.add_transcript(
                    TranscriptKind::Error,
                    format!("Error: Failed to read tower status: {message}"),
                );
                return;
            }
            if self.state.tower_mode {
                self.add_transcript(TranscriptKind::Notice, "Tower mode: ON");
                self.add_transcript(TranscriptKind::Info, "Tower is not initialized.");
            } else {
                self.add_transcript(TranscriptKind::Notice, "Tower mode: OFF");
            }
            return;
        }
        if sub == "teardown" {
            self.submit_user_prompt(TOWER_TEARDOWN_PROMPT);
            return;
        }
        let was_active = self.state.tower_mode;
        self.state.tower_mode = true;
        self.state.tower_base = Some(input.to_string());
        if was_active {
            self.add_transcript(TranscriptKind::Notice, format!("Tower base: {input}"));
        } else {
            self.add_transcript(
                TranscriptKind::Notice,
                format!("Tower mode: ON (base: {input})"),
            );
        }
    }

    fn apply_tower_mode(&mut self, enabled: bool, base: Option<String>) {
        let was_active = self.state.tower_mode;
        self.state.tower_mode = enabled;
        if enabled {
            if base.is_some() {
                self.state.tower_base = base;
            }
        } else {
            self.state.tower_base = None;
        }
        if was_active == enabled {
            self.add_transcript(
                TranscriptKind::Info,
                format!(
                    "Tower mode is already {}.",
                    if enabled { "on" } else { "off" }
                ),
            );
            return;
        }
        self.add_transcript(
            TranscriptKind::Notice,
            if enabled {
                "Tower mode: ON".to_string()
            } else {
                "Tower mode: OFF".to_string()
            },
        );
    }
}
