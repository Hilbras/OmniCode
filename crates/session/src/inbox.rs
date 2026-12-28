//! Durable inbox store operations: admission, projection and boundary
//! delivery (spec 0050a).
//!
//! Admission appends `inbox_enqueued` before execution; delivery appends the
//! visible message (`prompt_submitted` / `steer_delivered`) and then
//! `inbox_delivered`, which consumes the projected row. Pending rows are never
//! read by history reconstruction, so undelivered input is invisible to the
//! model. Control items deliver only `inbox_delivered` and never enter the
//! transcript.

use omnicode_kernel::{KernelError, Result};
use omnicode_protocol::{EventRecord, InboxKind};
use serde_json::json;

use crate::{MAIN_AGENT, SessionStore};

pub use crate::inbox_types::{
    DeliveredItem, DeliveryBoundary, InboxAdmission, InboxDelivery, InboxDraft, InboxItem,
    InboxStatus, new_inbox_item_id, select_delivery,
};
use crate::inbox_types::{item_from_row, validate_item_id};

impl SessionStore {
    /// Admit an inbox item before execution.
    ///
    /// Idempotent by `(session, item_id, kind)`: an identical retry returns the
    /// original item with `duplicate: true` and no new event; reusing an item
    /// id in another session or with another kind is a typed conflict.
    pub fn inbox_admit(&self, session_id: &str, draft: InboxDraft) -> Result<InboxAdmission> {
        validate_item_id(&draft.item_id)?;
        if draft.kind.is_visible() && !draft.text.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            return Err(KernelError::InvalidState(
                "inbox visible item requires non-empty text".into(),
            ));
        }
        self.open_session(session_id)?;
        let existing = self.index().inbox_lookup(&draft.item_id)?;
        if let Some(same) = existing
            .iter()
            .find(|row| row.session_id == session_id && row.kind == draft.kind.as_str())
        {
            return Ok(InboxAdmission {
                item: item_from_row(same.clone())?,
                duplicate: true,
                wake: false,
                enqueued_event: None,
            });
        }
        if let Some(other) = existing.first() {
            return Err(KernelError::InboxConflict {
                item_id: draft.item_id,
                existing_session: other.session_id.clone(),
                existing_kind: other.kind.clone(),
                requested_session: session_id.to_string(),
                requested_kind: draft.kind.as_str().to_string(),
            });
        }
        let event = self.append_event(
            session_id,
            MAIN_AGENT,
            "inbox_enqueued",
            json!({
                "item_id": draft.item_id,
                "kind": draft.kind.as_str(),
                "text": draft.text,
                "payload": draft.payload,
                "resume": draft.resume,
            }),
        )?;
        let row = self
            .index()
            .inbox_get(session_id, &draft.item_id)?
            .ok_or_else(|| {
                KernelError::InvalidState(format!(
                    "inbox item {} missing after enqueue",
                    draft.item_id
                ))
            })?;
        Ok(InboxAdmission {
            item: item_from_row(row)?,
            duplicate: false,
            wake: draft.resume,
            enqueued_event: Some(event),
        })
    }

    /// Pending inbox items for one session in enqueue order.
    pub fn inbox_pending(&self, session_id: &str) -> Result<Vec<InboxItem>> {
        self.open_session(session_id)?;
        self.index()
            .inbox_pending(session_id)?
            .into_iter()
            .map(item_from_row)
            .collect()
    }

    /// Deliver the items eligible at `boundary`, consuming rows atomically with
    /// the visible message insert (wire order: visible message, then marker).
    pub fn inbox_deliver(
        &self,
        session_id: &str,
        boundary: DeliveryBoundary,
    ) -> Result<InboxDelivery> {
        let pending = self.inbox_pending(session_id)?;
        let selected = select_delivery(&pending, boundary);
        let mut items = Vec::with_capacity(selected.len());
        for index in selected {
            let item = &pending[index];
            items.push(self.deliver_one(session_id, item)?);
        }
        Ok(InboxDelivery { items })
    }

    /// Mark an already-delivered external item (for example a steer whose
    /// visible `steer_delivered` record the agent loop emitted) as delivered.
    pub fn inbox_mark_delivered(
        &self,
        session_id: &str,
        item_id: &str,
    ) -> Result<Option<EventRecord>> {
        self.open_session(session_id)?;
        let Some(row) = self.index().inbox_get(session_id, item_id)? else {
            return Ok(None);
        };
        if row.status != "pending" {
            return Ok(None);
        }
        let item = item_from_row(row)?;
        let event = self.append_event(
            session_id,
            MAIN_AGENT,
            "inbox_delivered",
            json!({
                "item_id": item.item_id,
                "kind": item.kind.as_str(),
                "text": item.text,
                "resume": item.resume,
                "via": "external",
            }),
        )?;
        Ok(Some(event))
    }

    fn deliver_one(&self, session_id: &str, item: &InboxItem) -> Result<DeliveredItem> {
        if item.kind.is_control() {
            let event = self.append_event(
                session_id,
                MAIN_AGENT,
                "inbox_delivered",
                json!({
                    "item_id": item.item_id,
                    "kind": item.kind.as_str(),
                    "control": item.payload,
                    "resume": item.resume,
                }),
            )?;
            let mut done = item.clone();
            done.status = InboxStatus::Delivered;
            done.delivered_seq = Some(event.seq);
            return Ok(DeliveredItem {
                item: done,
                event,
                visible_event: None,
            });
        }
        let text = item.text.as_deref().unwrap_or("");
        let (visible_kind, payload) = match item.kind {
            InboxKind::Steer => (
                "steer_delivered",
                json!({ "text": text, "inbox_item_id": item.item_id }),
            ),
            InboxKind::Synthetic => {
                let source = item
                    .payload
                    .get("source")
                    .and_then(|v| v.as_str())
                    .unwrap_or("inbox");
                (
                    "prompt_submitted",
                    json!({
                        "text": text,
                        "synthetic": true,
                        "source": source,
                        "inbox_item_id": item.item_id,
                    }),
                )
            }
            _ => (
                "prompt_submitted",
                json!({ "text": text, "inbox_item_id": item.item_id }),
            ),
        };
        let visible = self.append_event(session_id, MAIN_AGENT, visible_kind, payload)?;
        let event = self.append_event(
            session_id,
            MAIN_AGENT,
            "inbox_delivered",
            json!({
                "item_id": item.item_id,
                "kind": item.kind.as_str(),
                "text": text,
                "visible_kind": visible_kind,
                "visible_seq": visible.seq,
                "resume": item.resume,
            }),
        )?;
        let mut done = item.clone();
        done.status = InboxStatus::Delivered;
        done.delivered_seq = Some(event.seq);
        Ok(DeliveredItem {
            item: done,
            event,
            visible_event: Some(visible),
        })
    }
}
