//! `/yolo`, `/auto`, `/permission` — permission mode picker.

use omnicode_config::PermissionMode;
use ratatui::text::Line;

use crate::keys::KeyEvent;
use crate::pages::PageAction;
use crate::pages::widgets::{ChoiceOption, ChoicePicker, PickerOutcome};
use crate::state::AppState;
use crate::state::permission_copy;
use crate::theme::Palette;

/// `Select permission mode` picker.
pub struct PermissionPage {
    pub picker: ChoicePicker,
}

impl PermissionPage {
    pub fn new(current: PermissionMode, initial: Option<PermissionMode>) -> Self {
        let options = vec![
            PermissionMode::Manual,
            PermissionMode::Yolo,
            PermissionMode::Auto,
        ]
        .into_iter()
        .map(|m| {
            let (name, desc) = permission_copy(m);
            ChoiceOption::new(mode_value(m), name, desc)
        })
        .collect::<Vec<_>>();
        let mut picker = ChoicePicker::new("Select permission mode", options)
            .with_current(Some(mode_value(current)));
        if let Some(init) = initial
            && let Some(idx) = picker
                .options
                .iter()
                .position(|o| o.value == mode_value(init))
        {
            picker.selected = idx;
            picker.page = 0;
        }
        picker.hint = "↑↓ navigate · Enter select · Esc cancel".to_string();
        Self { picker }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent, state: &mut AppState) -> PageAction {
        match self.picker.handle_key(ev) {
            PickerOutcome::Continue => PageAction::Continue,
            PickerOutcome::Cancel => PageAction::Close,
            PickerOutcome::Select(value) => {
                let mode = parse_mode(&value);
                if mode == state.permission_mode {
                    let (name, _) = permission_copy(mode);
                    return PageAction::Notice(format!("Permission mode unchanged: {name}."));
                }
                state.permission_mode = mode;
                state.save_config();
                let (name, desc) = permission_copy(mode);
                if mode == PermissionMode::Manual {
                    PageAction::Notice(format!("Permission mode: {name}"))
                } else {
                    PageAction::Notice(format!("Permission mode: {name}\n{desc}"))
                }
            }
        }
    }

    pub fn lines(&self, palette: &Palette) -> Vec<Line<'static>> {
        self.picker.lines(palette)
    }
}

pub fn mode_value(mode: PermissionMode) -> String {
    match mode {
        PermissionMode::Manual => "manual".into(),
        PermissionMode::Yolo => "yolo".into(),
        PermissionMode::Auto => "auto".into(),
    }
}

pub fn parse_mode(value: &str) -> PermissionMode {
    match value {
        "manual" => PermissionMode::Manual,
        "yolo" => PermissionMode::Yolo,
        _ => PermissionMode::Auto,
    }
}

/// The `/yolo` command: open the picker with yolo pre-selected.
pub fn yolo_picker(current: PermissionMode) -> PermissionPage {
    PermissionPage::new(current, Some(PermissionMode::Yolo))
}

/// The `/auto` command: open the picker with auto pre-selected.
pub fn auto_picker(current: PermissionMode) -> PermissionPage {
    PermissionPage::new(current, Some(PermissionMode::Auto))
}

/// The `/permission` command: open the picker on the current mode.
pub fn current_picker(current: PermissionMode) -> PermissionPage {
    PermissionPage::new(current, None)
}
