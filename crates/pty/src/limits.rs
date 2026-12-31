//! Bounds of the PTY service (spec 0054a R1): every queue, buffer and read
//! is bounded by bytes or counts so one noisy child cannot exhaust the host.

/// Bytes buffered for the child's stdin before a write is refused.
pub const WRITER_QUEUE_BYTES: usize = 64 * 1024;
/// Bytes of unprocessed output held by the actor before it forces a flush.
pub const ACTOR_QUEUE_BYTES: usize = 256 * 1024;
/// Raw replay tail kept for late observers (absolute byte offsets).
pub const REPLAY_BYTES: usize = 256 * 1024;
/// Scrollback rows kept by the VT screen.
pub const SCROLLBACK_ROWS: usize = 2000;
/// Output chunks are coalesced up to this size…
pub const COALESCE_BYTES: usize = 8 * 1024;
/// …or until this many milliseconds after the first pending byte.
pub const COALESCE_MS: u64 = 1;
/// A single row read returns at most this many bytes.
pub const ROW_READ_MAX_BYTES: usize = 1024 * 1024;
/// A single snapshot/frame carries at most this many rows.
pub const FRAME_MAX_ROWS: usize = 4096;
/// Rows read in one call when the caller does not ask for a range.
pub const ROW_READ_DEFAULT: usize = 200;
/// Default terminal size.
pub const DEFAULT_ROWS: u16 = 24;
pub const DEFAULT_COLS: u16 = 80;
/// Largest size a resize may request.
pub const MAX_ROWS: u16 = 1000;
pub const MAX_COLS: u16 = 2000;
/// Bytes read from the PTY per read call.
pub const READ_CHUNK: usize = 64 * 1024;
