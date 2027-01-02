//! Owned snapshot and bounded row-read values (spec 0054a R7). Nothing here
//! borrows from the VT parser: snapshots cross threads and serialize.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::terminal::TerminalStatus;

/// Everything a client needs to render a terminal without the VT parser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalSnapshot {
    pub id: String,
    pub command: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub created_at_ms: i64,
    pub rows: u16,
    pub cols: u16,
    pub cursor_row: u16,
    pub cursor_col: u16,
    /// Plain screen text (visible rows, no escapes).
    pub text: String,
    /// VT state that re-establishes the screen at `rows`/`cols`.
    pub checkpoint: String,
    /// Absolute offset of the oldest byte kept in the replay tail.
    pub replay_start_offset: u64,
    /// Absolute offset just past the newest byte.
    pub replay_end_offset: u64,
    /// The replay tail dropped older bytes (start_offset > 0).
    pub replay_truncated: bool,
    /// Title announced by the program (OSC 0/2).
    pub vt_title: Option<String>,
    /// Explicit user rename.
    pub user_title: Option<String>,
    /// Effective title: user title, else the VT title.
    pub title: Option<String>,
    /// Foreground process group leader of the TTY, when known.
    pub foreground_pgid: Option<i32>,
    pub status: TerminalStatus,
    pub eof: bool,
    pub exit_code: Option<i32>,
}

/// A bounded read of visible rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalRows {
    pub start: usize,
    pub total: usize,
    pub rows: Vec<String>,
    /// More rows exist after this read.
    pub truncated: bool,
    /// Total bytes in `rows`.
    pub bytes: usize,
}
