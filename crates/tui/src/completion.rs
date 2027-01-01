//! Live slash-command completion: opens on `/` and filters as the name is typed.

use crate::app::App;
use crate::keys::{KeyCode, KeyEvent};

impl App {
    /// True while the draft is a slash input.
    pub(crate) fn slash_active(&self) -> bool {
        self.draft.starts_with('/')
    }

    /// Recompute the completion list from the current draft (command names or
    /// a command's leading argument token).
    pub(crate) fn update_slash_matches(&mut self) {
        if !self.draft.starts_with('/') {
            self.slash_matches.clear();
            self.completion_selected = 0;
            return;
        }
        let plugins = self.plugin_completions();
        let skills = self.skill_completions();
        self.slash_matches =
            crate::commands::complete_input_with_skills(&self.draft, &plugins, &skills);
        if self.completion_selected >= self.slash_matches.len() {
            self.completion_selected = self.slash_matches.len().saturating_sub(1);
        }
    }

    /// Dynamic plugin command completions for the current home/config.
    pub(crate) fn plugin_completions(&self) -> Vec<crate::commands::PluginCompletion> {
        omnicode_sdk::plugins_runtime::commands(&self.state.home, &self.state.config)
            .into_iter()
            .map(|cmd| crate::commands::PluginCompletion {
                name: cmd.slash_name(),
                description: cmd.description,
            })
            .collect()
    }

    /// Replace the draft with the highlighted completion and close the popup.
    fn accept_completion(&mut self) {
        if let Some(item) = self.slash_matches.get(self.completion_selected) {
            self.draft = if let Some(skill) = &item.skill {
                format!("/skill:{} ", skill.name)
            } else {
                match (&item.plugin, item.arg) {
                    (Some(plugin), _) => format!("/{} ", plugin.name),
                    (None, Some(arg)) => format!("/{} {}", item.command.name, arg.value),
                    (None, None) => format!("/{} ", item.command.name),
                }
            };
            self.cursor = self.draft.len();
            self.slash_matches.clear();
            self.completion_selected = 0;
        }
    }

    /// Handle navigation/accept keys while the popup is open.
    /// Returns `Some(redraw)` when the key was consumed.
    pub(crate) fn handle_completion_key(&mut self, ev: &KeyEvent) -> Option<bool> {
        if self.slash_matches.is_empty() {
            return None;
        }
        match ev.code {
            KeyCode::Up => {
                self.completion_selected = self.completion_selected.saturating_sub(1);
                Some(true)
            }
            KeyCode::Down => {
                if self.completion_selected + 1 < self.slash_matches.len() {
                    self.completion_selected += 1;
                }
                Some(true)
            }
            KeyCode::Tab => {
                self.accept_completion();
                Some(true)
            }
            KeyCode::Escape => {
                self.slash_matches.clear();
                self.completion_selected = 0;
                Some(true)
            }
            KeyCode::Enter => {
                // Old TUI: `tui.select.confirm` applies the highlighted completion
                // and then falls through to submit it. So `/mod` + Enter runs `/model`.
                self.accept_completion();
                None
            }
            _ => None,
        }
    }
}
