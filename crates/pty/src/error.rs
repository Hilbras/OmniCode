//! Errors of the PTY service (spec 0054a).

/// Errors of the PTY service.
#[derive(Debug, thiserror::Error)]
pub enum PtyError {
    #[error("terminal '{0}' not found")]
    NotFound(String),
    #[error("terminal '{0}' is closed")]
    Closed(String),
    #[error("pty: {0}")]
    Io(String),
    #[error("terminal input queue is full (backpressure)")]
    Backpressure,
    #[error("terminal actor stopped")]
    ActorStopped,
    #[error("invalid terminal size {rows}x{cols}")]
    InvalidSize { rows: u16, cols: u16 },
}

pub(crate) fn io(error: impl std::fmt::Display) -> PtyError {
    PtyError::Io(error.to_string())
}
