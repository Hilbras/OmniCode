//! OmniCode background tasks (spec 0020a): durable per-session records,
//! supervised processes, bounded output previews and the task registry.

pub mod limits;
pub mod notify;
pub mod process;
mod process_events;
mod process_io;
pub mod record;
pub mod registry;
mod registry_port;
pub mod wait;

use thiserror::Error;

pub use limits::{Clock, SystemClock, system_clock};
pub use process::EventSink;
pub use record::{TaskRecord, TaskStore};
pub use registry::{TaskManager, TaskManagerConfig};

#[derive(Debug, Error)]
pub enum TaskError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("task json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("process: {0}")]
    Process(String),
    #[error("invalid task: {0}")]
    Invalid(String),
}
