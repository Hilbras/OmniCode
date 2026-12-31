//! Persistent PTY service core (spec 0054a): a service owning multiple PTYs,
//! each with a blocking reader, a writer, a waiter and an actor thread; the
//! VT emulation and replay tail live on the actor thread only, every queue is
//! bounded by bytes, and snapshots are owned values safe to cross threads.

pub mod actor;
pub mod controller;
pub mod error;
pub mod limits;
pub mod queue;
pub mod replay;
pub mod service;
pub mod snapshot;
pub mod terminal;
pub mod tickets;
pub mod vt;

pub use controller::{BurstBudget, BurstVerdict, Role, Roles};
pub use error::PtyError;
pub use replay::{ReplayRead, ReplayTail};
pub use service::PtyService;
pub use snapshot::{TerminalRows, TerminalSnapshot};
pub use terminal::{PtyEvent, TerminalId, TerminalSpec, TerminalStatus};
pub use tickets::{AttachGrant, AttachTickets, TICKET_TTL_MS};
pub use vt::{OscTitle, Vt, scan_osc_titles};
