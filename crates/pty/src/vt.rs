//! VT state (spec 0054a R3): the screen emulation lives on the actor thread
//! only. `vt100` owns the grid; OSC 0/2 titles are scanned here because the
//! crate does not expose them. A checkpoint is the formatted VT state that
//! re-establishes the screen at the current size.

use std::num::NonZeroU16;

use crate::limits::{MAX_COLS, MAX_ROWS};

/// One OSC title sequence found in output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OscTitle {
    /// OSC 0: icon name and window title.
    Both(String),
    /// OSC 2: window title only.
    Window(String),
}

fn clamp_size(rows: u16, cols: u16) -> (u16, u16) {
    (rows.clamp(1, MAX_ROWS), cols.clamp(1, MAX_COLS))
}

fn nonzero(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value.max(1)).expect("max(1) is non-zero")
}

/// Scan `data` for complete OSC 0/2 sequences terminated by BEL or ST
/// (`ESC \`). An unterminated sequence at the end is ignored (the next chunk
/// may complete it only when the caller keeps the tail; the actor feeds
/// coalesced chunks, so titles split across chunks are rare but harmless).
pub fn scan_osc_titles(data: &[u8]) -> Vec<OscTitle> {
    let mut out = Vec::new();
    let mut index = 0;
    while index + 2 < data.len() {
        if data[index] != 0x1b || data[index + 1] != b']' {
            index += 1;
            continue;
        }
        let start = index + 2;
        // Find the terminator: BEL (0x07) or ST (ESC \).
        let mut end = None;
        let mut terminator_len = 0;
        let mut cursor = start;
        while cursor < data.len() {
            if data[cursor] == 0x07 {
                end = Some(cursor);
                terminator_len = 1;
                break;
            }
            if data[cursor] == 0x1b && cursor + 1 < data.len() && data[cursor + 1] == b'\\' {
                end = Some(cursor);
                terminator_len = 2;
                break;
            }
            cursor += 1;
        }
        let Some(end) = end else {
            break; // unterminated: stop scanning this chunk
        };
        let body = String::from_utf8_lossy(&data[start..end]);
        let (code, rest) = match body.split_once(';') {
            Some((code, rest)) => (code.trim(), rest),
            None => (body.trim(), ""),
        };
        match code {
            "0" => out.push(OscTitle::Both(rest.to_string())),
            "2" => out.push(OscTitle::Window(rest.to_string())),
            _ => {}
        }
        index = end + terminator_len;
    }
    out
}

/// The screen emulation for one terminal.
pub struct Vt {
    parser: vt100::Parser,
    rows: u16,
    cols: u16,
    vt_title: Option<String>,
    user_title: Option<String>,
}

impl Vt {
    pub fn new(rows: u16, cols: u16, scrollback: usize) -> Self {
        let (rows, cols) = clamp_size(rows, cols);
        Self {
            parser: vt100::Parser::new(nonzero(rows), nonzero(cols), scrollback),
            rows,
            cols,
            vt_title: None,
            user_title: None,
        }
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    pub fn cols(&self) -> u16 {
        self.cols
    }

    /// Feed output; returns the titles announced in this chunk (last wins).
    pub fn process(&mut self, data: &[u8]) -> Option<String> {
        self.parser.process(data);
        let mut changed = None;
        for title in scan_osc_titles(data) {
            let text = match title {
                OscTitle::Both(text) | OscTitle::Window(text) => text,
            };
            if self.vt_title.as_deref() != Some(text.as_str()) {
                self.vt_title = Some(text.clone());
                changed = Some(text);
            }
        }
        changed
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        let (rows, cols) = clamp_size(rows, cols);
        self.rows = rows;
        self.cols = cols;
        self.parser.set_size(nonzero(rows), nonzero(cols));
    }

    /// Explicit user rename; takes precedence over the VT title. `None`
    /// clears the user title (the VT title shows again).
    pub fn set_user_title(&mut self, title: Option<String>) {
        self.user_title = title.filter(|title| !title.trim().is_empty());
    }

    /// Effective title: user title first, then OSC 0/2.
    pub fn effective_title(&self) -> Option<String> {
        self.user_title.clone().or_else(|| self.vt_title.clone())
    }

    pub fn vt_title(&self) -> Option<&str> {
        self.vt_title.as_deref()
    }

    pub fn user_title(&self) -> Option<&str> {
        self.user_title.as_deref()
    }

    pub fn cursor(&self) -> (u16, u16) {
        self.parser.screen().cursor_position()
    }

    /// Plain screen text (visible rows, no escapes).
    pub fn plain_text(&self) -> String {
        self.parser.screen().contents()
    }

    /// VT state that re-establishes the screen (checkpoint).
    pub fn checkpoint(&self) -> String {
        self.parser.screen().state_formatted()
    }

    /// Visible rows as plain text.
    pub fn row_texts(&self) -> Vec<String> {
        self.parser.screen().rows(0, self.cols).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc_titles_are_scanned_with_bel_and_st_terminators() {
        let titles = scan_osc_titles(b"before\x1b]0;hello\x07after");
        assert_eq!(titles, vec![OscTitle::Both("hello".into())]);
        let titles = scan_osc_titles(b"\x1b]2;win\x1b\\x");
        assert_eq!(titles, vec![OscTitle::Window("win".into())]);
        assert!(scan_osc_titles(b"\x1b]0;unterminated").is_empty());
        assert!(scan_osc_titles(b"\x1b]1;icon\x07").is_empty());
        let titles = scan_osc_titles(b"\x1b]0;a\x07\x1b]2;b\x1b\\");
        assert_eq!(
            titles,
            vec![OscTitle::Both("a".into()), OscTitle::Window("b".into())]
        );
    }

    #[test]
    fn vt_processes_text_resizes_and_keeps_user_title_precedence() {
        let mut vt = Vt::new(4, 20, 10);
        assert!(vt.process(b"hello\x1b]2;from-vt\x07").is_some());
        assert!(vt.plain_text().contains("hello"));
        assert_eq!(vt.vt_title(), Some("from-vt"));
        assert_eq!(vt.effective_title().as_deref(), Some("from-vt"));
        vt.set_user_title(Some("mine".into()));
        assert_eq!(vt.effective_title().as_deref(), Some("mine"));
        vt.set_user_title(None);
        assert_eq!(vt.effective_title().as_deref(), Some("from-vt"));

        vt.resize(6, 30);
        assert_eq!((vt.rows(), vt.cols()), (6, 30));
        assert!(vt.plain_text().contains("hello"));
        let checkpoint = vt.checkpoint();
        assert!(checkpoint.contains("hello"), "{checkpoint:?}");
        let (_, col) = vt.cursor();
        assert_eq!(col, 5);
    }
}
