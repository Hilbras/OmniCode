//! Decoded key events (independent of the crossterm backend).

/// A normalized keyboard event for the TUI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEvent {
    pub code: KeyCode,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyCode {
    Char(char),
    Enter,
    /// Shift-Enter (newline without submitting).
    Newline,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Tab,
    BackTab,
    Backspace,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
}

impl KeyEvent {
    pub fn new(code: KeyCode) -> Self {
        Self {
            code,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    pub fn printable(&self) -> Option<char> {
        match self.code {
            KeyCode::Char(c) if !self.ctrl && !self.alt => Some(c),
            _ => None,
        }
    }

    pub fn is_ctrl(&self, c: char) -> bool {
        self.ctrl && self.code == KeyCode::Char(c.to_ascii_lowercase())
    }
}

/// Convenience constructors used by tests and pages.
pub fn key_char(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c))
}

pub fn key_enter() -> KeyEvent {
    KeyEvent::new(KeyCode::Enter)
}

pub fn key_newline() -> KeyEvent {
    KeyEvent::new(KeyCode::Newline)
}

pub fn key_escape() -> KeyEvent {
    KeyEvent::new(KeyCode::Escape)
}

pub fn key_backspace() -> KeyEvent {
    KeyEvent::new(KeyCode::Backspace)
}

pub fn key_up() -> KeyEvent {
    KeyEvent::new(KeyCode::Up)
}

pub fn key_down() -> KeyEvent {
    KeyEvent::new(KeyCode::Down)
}

pub fn key_left() -> KeyEvent {
    KeyEvent::new(KeyCode::Left)
}

pub fn key_right() -> KeyEvent {
    KeyEvent::new(KeyCode::Right)
}

pub fn key_tab() -> KeyEvent {
    KeyEvent::new(KeyCode::Tab)
}

pub fn key_page_up() -> KeyEvent {
    KeyEvent::new(KeyCode::PageUp)
}

pub fn key_page_down() -> KeyEvent {
    KeyEvent::new(KeyCode::PageDown)
}

pub fn key_home() -> KeyEvent {
    KeyEvent::new(KeyCode::Home)
}

pub fn key_end() -> KeyEvent {
    KeyEvent::new(KeyCode::End)
}

pub fn key_ctrl(c: char) -> KeyEvent {
    let mut k = KeyEvent::new(KeyCode::Char(c));
    k.ctrl = true;
    k
}
