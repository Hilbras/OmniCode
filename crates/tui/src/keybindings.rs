//! Keyboard shortcut table shown by `/help` (spec 0028b).
//!
//! Kept as data so the help page and keybinding tests share one source of
//! truth for the documented key surface.

/// One documented keyboard shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyBinding {
    pub keys: &'static str,
    pub description: &'static str,
}

pub const SHORTCUTS: &[KeyBinding] = &[
    KeyBinding {
        keys: "Shift-Tab",
        description: "Toggle plan mode",
    },
    KeyBinding {
        keys: "Shift-Enter / Ctrl-J",
        description: "Insert newline",
    },
    KeyBinding {
        keys: "Ctrl-G",
        description: "Edit in external editor ($VISUAL / $EDITOR)",
    },
    KeyBinding {
        keys: "Ctrl--",
        description: "Undo input edit",
    },
    KeyBinding {
        keys: "Esc Esc",
        description: "Undo selector (idle, empty input)",
    },
    KeyBinding {
        keys: "Ctrl-O",
        description: "Toggle tool output / compaction summary expansion",
    },
    KeyBinding {
        keys: "Ctrl-T",
        description: "Expand / collapse the todo list (when truncated)",
    },
    KeyBinding {
        keys: "Ctrl-S",
        description: "Steer — inject a follow-up during streaming",
    },
    KeyBinding {
        keys: "Ctrl-C",
        description: "Interrupt stream / clear input (twice to exit)",
    },
    KeyBinding {
        keys: "Ctrl-D",
        description: "Exit (on empty input; twice to confirm)",
    },
    KeyBinding {
        keys: "Ctrl-B",
        description: "Background a running `!` shell command",
    },
    KeyBinding {
        keys: "Ctrl-P / Ctrl-N",
        description: "Page NotifyUser updates (Ctrl-N focuses)",
    },
    KeyBinding {
        keys: "Ctrl-E",
        description: "Expand approval preview",
    },
    KeyBinding {
        keys: "Esc",
        description: "Close dialogs / interrupt streaming",
    },
    KeyBinding {
        keys: "↑ / ↓",
        description: "Browse input history / completion list",
    },
    KeyBinding {
        keys: "Enter",
        description: "Submit",
    },
    KeyBinding {
        keys: "Tab",
        description: "Accept the highlighted slash completion",
    },
    KeyBinding {
        keys: "PageUp / PageDown",
        description: "Page the transcript (4-line overlap)",
    },
    KeyBinding {
        keys: "Home / End",
        description: "Jump to top/bottom of the transcript when it can scroll",
    },
    KeyBinding {
        keys: "← / → / Home / End",
        description: "Cursor movement in the editor",
    },
    KeyBinding {
        keys: "Backspace / Delete",
        description: "Edit the draft",
    },
];

/// Look up a documented binding description by its key label.
pub fn describe(keys: &str) -> Option<&'static str> {
    SHORTCUTS
        .iter()
        .find(|binding| binding.keys == keys)
        .map(|binding| binding.description)
}
