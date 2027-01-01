//! Pages shown above the editor: trust gate, pickers, managers, help.

pub mod approval;
pub mod approval_preview;
pub mod connectors;
pub mod editor;
pub mod experiments;
pub mod form;
pub mod goal_queue;
pub mod goal_start;
pub mod help;
pub mod mcp;
pub mod mcp_actions;
pub mod mcp_forms;
pub mod memory;
pub mod memory_cmd;
mod memory_render;
pub mod model;
pub mod model_helpers;
pub mod model_render;
pub mod permission;
pub mod plugins;
pub mod plugins_cmd;
pub mod providers;
pub mod providers_add;
pub mod providers_add_finish;
pub mod providers_dialogs;
pub mod question;
pub mod question_keys;
pub mod question_render;
pub mod question_submit;
pub mod restore;
pub mod sessions;
pub mod sessions_render;
pub mod sessions_replay;
pub mod sessions_time;
pub mod settings;
pub mod skills;
pub mod subagents;
pub mod swarm_start;
pub mod tasks;
mod tasks_render;
pub mod trust;
pub mod undo_selector;
pub mod widgets;
pub mod widgets_text;

pub use form::{Form, FormField, FormOutcome};
pub use widgets::{ChoiceOption, ChoicePicker, PickerOutcome};

use ratatui::text::Line;

use crate::keys::KeyEvent;
use crate::state::AppState;
use crate::theme::Palette;

/// What the app should do after a page handled a key.
#[derive(Debug, Clone, PartialEq)]
pub enum PageAction {
    /// Redraw with the page still open.
    Continue,
    /// Close the page and redraw.
    Close,
    /// Close and exit the app.
    Exit,
    /// Close and show a notice in the transcript.
    Notice(String),
    /// Permission mode chosen from the picker: sync the durable session
    /// override, persist config and show the notice.
    PermissionMode(omnicode_config::PermissionMode),
    /// Close and print an error in the transcript.
    Error(String),
    /// First-run trust accepted (close + mark trusted).
    Trusted,
    /// Choice from the swarm start permission prompt.
    SwarmChoice {
        choice: String,
        task: Option<String>,
        start_was_on: bool,
    },
    /// Choice from the goal start permission prompt.
    GoalChoice {
        choice: String,
        objective: String,
        replace: bool,
        raw_args: String,
    },
    /// Resume the selected session from the `/sessions` picker.
    SessionSelect(String),
    /// Delete the selected session from the `/sessions` picker.
    SessionDelete(String),
    /// External editor returned edited draft text.
    EditorText(String),
    /// Restore files from a recorded history turn.
    RestoreTurn { turn: u64 },
    /// Undo `count` prompts from the Esc Esc undo selector.
    UndoPrompt { count: usize },
}

/// The active page (only one at a time; sub-pages are pushed via `Page::child`).
pub enum Page {
    Trust(trust::TrustPage),
    Permission(permission::PermissionPage),
    Model(model::ModelPage),
    Providers(providers::ProvidersPage),
    Mcp(mcp::McpPage),
    Skills(skills::SkillsPage),
    Subagents(subagents::SubagentsPage),
    Tasks(Box<tasks::TasksPage>),
    Memory(Box<memory::MemoryPage>),
    Help(help::HelpPage),
    SwarmStart(swarm_start::SwarmStartPage),
    GoalStart(goal_start::GoalStartPage),
    GoalQueue(goal_queue::GoalQueuePage),
    Sessions(sessions::SessionsPage),
    Plugins(Box<plugins::PluginsPage>),
    Settings(settings::SettingsPage),
    Experiments(experiments::ExperimentsPage),
    Connectors(connectors::ConnectorsPage),
    Editor(editor::EditorPage),
    Restore(restore::RestorePage),
    UndoSelector(undo_selector::UndoSelectorPage),
}

impl Page {
    /// Handle one key event. `state` is mutated for direct actions (mode,
    /// model choice, config writes); the returned action tells the app what to do.
    pub fn handle_key(&mut self, ev: &KeyEvent, state: &mut AppState) -> PageAction {
        match self {
            Page::Trust(p) => p.handle_key(ev),
            Page::Permission(p) => p.handle_key(ev, state),
            Page::Model(p) => p.handle_key(ev, state),
            Page::Providers(p) => p.handle_key(ev, state),
            Page::Mcp(p) => p.handle_key(ev, state),
            Page::Skills(p) => p.handle_key(ev),
            Page::Subagents(p) => p.handle_key(ev),
            Page::Tasks(p) => p.handle_key(ev, state),
            Page::Memory(p) => p.handle_key(ev, state),
            Page::Help(p) => p.handle_key(ev),
            Page::SwarmStart(p) => p.handle_key(ev),
            Page::GoalStart(p) => p.handle_key(ev),
            Page::GoalQueue(p) => p.handle_key(ev),
            Page::Sessions(p) => p.handle_key(ev),
            Page::Plugins(p) => p.handle_key(ev, state),
            Page::Settings(p) => p.handle_key(ev, state),
            Page::Experiments(p) => p.handle_key(ev, state),
            Page::Connectors(p) => p.handle_key(ev),
            Page::Editor(p) => p.handle_key(ev, state),
            Page::Restore(p) => p.handle_key(ev),
            Page::UndoSelector(p) => p.handle_key(ev),
        }
    }

    /// A full-screen takeover covers the whole terminal; others replace the
    /// editor band (`inline`).
    pub fn is_takeover(&self) -> bool {
        matches!(
            self,
            Page::Skills(_)
                | Page::Subagents(_)
                | Page::Tasks(_)
                | Page::Memory(_)
                | Page::Mcp(_)
                | Page::Sessions(_)
                | Page::Plugins(_)
                | Page::Settings(_)
                | Page::Experiments(_)
                | Page::Connectors(_)
                | Page::Editor(_)
                | Page::Restore(_)
                | Page::UndoSelector(_)
        )
    }

    /// Render as styled lines for the given width/height.
    pub fn lines(
        &self,
        width: u16,
        height: u16,
        palette: &Palette,
        now_ms: i64,
    ) -> Vec<Line<'static>> {
        match self {
            Page::Trust(p) => p.lines(width, palette),
            Page::Permission(p) => p.picker.lines_with_width(width as usize, palette),
            Page::Model(p) => p.lines_with_width(width as usize, palette),
            Page::Providers(p) => p.lines_with_width(width as usize, palette),
            Page::Mcp(p) => p.lines(palette),
            Page::Skills(p) => p.lines(width, palette),
            Page::Subagents(p) => p.lines(width, palette),
            Page::Tasks(p) => p.lines(width, height, palette),
            Page::Memory(p) => p.lines(width, palette),
            Page::Help(p) => p.lines(
                width as usize,
                height.saturating_sub(4).max(8) as usize,
                palette,
            ),
            Page::SwarmStart(p) => p.lines(width, palette),
            Page::GoalStart(p) => p.lines(width, palette),
            Page::GoalQueue(p) => p.lines(width, palette),
            Page::Plugins(p) => p.lines(width, palette),
            Page::Settings(p) => p.lines(width, palette),
            Page::Experiments(p) => p.lines(width, palette),
            Page::Connectors(p) => p.lines(width, palette),
            Page::Editor(p) => p.lines(width, palette),
            Page::Restore(p) => p.lines(width, palette),
            Page::UndoSelector(p) => p.lines(width, palette),
            Page::Sessions(p) => {
                crate::pages::sessions_render::sessions_lines(p, width as usize, palette, now_ms)
            }
        }
    }
}
