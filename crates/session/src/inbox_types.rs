//! Inbox value types, admission drafts and pure boundary selection (0050a).

use omnicode_kernel::InboxRow;
use omnicode_kernel::{KernelError, Result};
use omnicode_protocol::{EventRecord, InboxKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InboxStatus {
    Pending,
    Delivered,
}

/// Compact, serializable inbox item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InboxItem {
    pub session_id: String,
    pub item_id: String,
    pub kind: InboxKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default)]
    pub payload: Value,
    pub resume: bool,
    pub seq: u64,
    pub status: InboxStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered_seq: Option<u64>,
}

/// Admission request for one item.
#[derive(Debug, Clone, PartialEq)]
pub struct InboxDraft {
    pub item_id: String,
    pub kind: InboxKind,
    pub text: Option<String>,
    pub payload: Value,
    pub resume: bool,
}

impl InboxDraft {
    fn new(item_id: impl Into<String>, kind: InboxKind, resume: bool) -> Self {
        Self {
            item_id: item_id.into(),
            kind,
            text: None,
            payload: json!({}),
            resume,
        }
    }

    pub fn user(item_id: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(item_id, InboxKind::User, true).with_text(text)
    }

    pub fn synthetic(item_id: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(item_id, InboxKind::Synthetic, true).with_text(text)
    }

    pub fn steer(item_id: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(item_id, InboxKind::Steer, true).with_text(text)
    }

    pub fn queue(item_id: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(item_id, InboxKind::Queue, true).with_text(text)
    }

    pub fn compaction_control(item_id: impl Into<String>, payload: Value) -> Self {
        Self::new(item_id, InboxKind::CompactionControl, true).with_payload(payload)
    }

    pub fn move_control(item_id: impl Into<String>, payload: Value) -> Self {
        Self::new(item_id, InboxKind::MoveControl, true).with_payload(payload)
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn with_payload(mut self, payload: Value) -> Self {
        self.payload = payload;
        self
    }

    pub fn with_resume(mut self, resume: bool) -> Self {
        self.resume = resume;
        self
    }
}

/// Result of one admission attempt.
#[derive(Debug, Clone, PartialEq)]
pub struct InboxAdmission {
    pub item: InboxItem,
    /// True when an identical `(session, item_id, kind)` was already admitted.
    pub duplicate: bool,
    /// True when this admission should wake execution (`resume: true`).
    pub wake: bool,
    /// The `inbox_enqueued` record (absent for duplicate retries).
    pub enqueued_event: Option<EventRecord>,
}

/// Delivery boundary at which pending items are promoted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryBoundary {
    /// Safe step boundary inside a running turn (steers only, stops at controls).
    Step,
    /// Idle boundary after a turn (one queued item, then steers).
    Idle,
}

/// One delivered item with its durable records.
#[derive(Debug, Clone, PartialEq)]
pub struct DeliveredItem {
    pub item: InboxItem,
    /// The `inbox_delivered` marker record.
    pub event: EventRecord,
    /// Visible transcript event (`prompt_submitted` / `steer_delivered`).
    pub visible_event: Option<EventRecord>,
}

/// Delivery outcome for one boundary call.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InboxDelivery {
    pub items: Vec<DeliveredItem>,
}

impl InboxDelivery {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn controls(&self) -> Vec<&DeliveredItem> {
        self.items
            .iter()
            .filter(|d| d.item.kind.is_control())
            .collect()
    }

    /// Whether this batch promotes user input (resets the agent step allowance).
    pub fn promotes_user_input(&self) -> bool {
        self.items.iter().any(|d| {
            matches!(
                d.item.kind,
                InboxKind::User | InboxKind::Queue | InboxKind::Steer
            )
        })
    }
}

/// New globally-unique item id (time ordered, no external dependency).
pub fn new_inbox_item_id() -> String {
    format!("inbox-{}", crate::meta::uuid_v7_like())
}

/// Pure boundary selection over pending items in enqueue order.
pub fn select_delivery(pending: &[InboxItem], boundary: DeliveryBoundary) -> Vec<usize> {
    let mut out = Vec::new();
    let mut queued = 0usize;
    for (index, item) in pending.iter().enumerate() {
        if item.kind.is_control() {
            // A control item forms a boundary: deliver it only when it is the
            // first item in the batch; otherwise stop before it.
            if out.is_empty() {
                out.push(index);
            }
            break;
        }
        match item.kind {
            InboxKind::Queue => match boundary {
                DeliveryBoundary::Step => continue,
                DeliveryBoundary::Idle => {
                    if queued >= 1 {
                        break;
                    }
                    queued += 1;
                    out.push(index);
                }
            },
            _ => out.push(index),
        }
    }
    out
}

pub(crate) fn item_from_row(row: InboxRow) -> Result<InboxItem> {
    let kind = InboxKind::parse(&row.kind)
        .ok_or_else(|| KernelError::InvalidState(format!("unknown inbox kind: {}", row.kind)))?;
    let payload = serde_json::from_str(&row.payload).unwrap_or_else(|_| json!({}));
    Ok(InboxItem {
        session_id: row.session_id,
        item_id: row.item_id,
        kind,
        text: row.text,
        payload,
        resume: row.resume,
        seq: row.seq,
        status: if row.status == "delivered" {
            InboxStatus::Delivered
        } else {
            InboxStatus::Pending
        },
        delivered_seq: row.delivered_seq,
    })
}

pub(crate) fn validate_item_id(item_id: &str) -> Result<()> {
    let ok = !item_id.is_empty()
        && item_id.len() <= 128
        && item_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && item_id != "."
        && item_id != "..";
    if ok {
        Ok(())
    } else {
        Err(KernelError::InvalidState(format!(
            "invalid inbox item id: {item_id}"
        )))
    }
}
