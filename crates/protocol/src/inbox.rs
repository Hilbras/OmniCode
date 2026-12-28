//! Durable inbox contract shared by the kernel projection, session store and
//! SDK: item kinds and wire strings (spec 0050a).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Kind of a durable inbox item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InboxKind {
    /// User-authored prompt admitted before execution.
    User,
    /// Host/system generated prompt (task notification, cron, goal).
    Synthetic,
    /// Mid-turn steer delivered at the next safe step boundary.
    Steer,
    /// Queued prompt delivered at the next idle boundary.
    Queue,
    /// Compaction control action (runs without entering the transcript).
    CompactionControl,
    /// Session move control action (runs without entering the transcript).
    MoveControl,
}

impl InboxKind {
    /// Wire string used in events and projections.
    pub fn as_str(self) -> &'static str {
        match self {
            InboxKind::User => "user",
            InboxKind::Synthetic => "synthetic",
            InboxKind::Steer => "steer",
            InboxKind::Queue => "queue",
            InboxKind::CompactionControl => "compaction_control",
            InboxKind::MoveControl => "move_control",
        }
    }

    /// Parse a wire string; `None` for unknown kinds.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "user" => Some(InboxKind::User),
            "synthetic" => Some(InboxKind::Synthetic),
            "steer" => Some(InboxKind::Steer),
            "queue" => Some(InboxKind::Queue),
            "compaction_control" => Some(InboxKind::CompactionControl),
            "move_control" => Some(InboxKind::MoveControl),
            _ => None,
        }
    }

    /// Control items run as actions and never enter the visible transcript.
    pub fn is_control(self) -> bool {
        matches!(self, InboxKind::CompactionControl | InboxKind::MoveControl)
    }

    /// Visible items become a user/synthetic message on delivery.
    pub fn is_visible(self) -> bool {
        !self.is_control()
    }
}

/// Canonical kind name table (wire strings; do not rename).
pub const INBOX_KIND_NAMES: &[&str] = &[
    "user",
    "synthetic",
    "steer",
    "queue",
    "compaction_control",
    "move_control",
];
