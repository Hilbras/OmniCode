//! OmniCode wire contract: one source of truth for records exchanged between
//! surfaces (CLI/TUI, daemon, web, desktop) and stored in the session log.
//!
//! Every type derives `JsonSchema` so the TypeScript bindings and OpenAPI
//! spec can be generated from these Rust definitions (no hand-written drift).

pub mod event;
pub mod inbox;
pub mod session;
pub mod version;

pub use event::{EventKind, EventRecord, KIND_NAMES};
pub use inbox::{INBOX_KIND_NAMES, InboxKind};
pub use session::{AgentId, SessionId, SessionMeta};
pub use version::{PROTOCOL_VERSION, WIRE_VERSION};

/// Result type used across protocol parsing helpers.
pub type ProtoResult<T> = Result<T, ProtoError>;

#[derive(Debug, thiserror::Error)]
pub enum ProtoError {
    #[error("invalid identifier: {0}")]
    InvalidId(String),
    #[error("unknown event kind: {0}")]
    UnknownKind(String),
    #[error("unsupported wire version: {0}")]
    UnsupportedWireVersion(u8),
}
