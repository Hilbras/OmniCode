//! History bounds and retention defaults (spec 0023a).

/// Largest file captured into the blob CAS (larger files are skipped).
pub const MAX_SNAPSHOT_BYTES: u64 = 4 * 1024 * 1024;

/// Default number of newest turns retained in `history/turns.jsonl`.
pub const DEFAULT_RETENTION_TURNS: usize = 50;

/// Default bounded diff output in characters.
pub const MAX_DIFF_CHARS: usize = 16_000;

/// Upper bound on files tracked for one turn.
pub const MAX_TURN_FILES: usize = 512;

/// How many turns to keep when pruning oldest-first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionPolicy {
    pub max_turns: usize,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            max_turns: DEFAULT_RETENTION_TURNS,
        }
    }
}

impl RetentionPolicy {
    pub fn new(max_turns: usize) -> Self {
        Self {
            max_turns: max_turns.max(1),
        }
    }
}
