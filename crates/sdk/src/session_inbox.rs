//! SessionHandle durable inbox surface (spec 0050a): admission before
//! execution, boundary delivery, and durable steer mapping.

use serde_json::json;

use omnicode_session::inbox::{
    DeliveryBoundary, InboxAdmission, InboxDelivery, InboxDraft, InboxItem, new_inbox_item_id,
};

use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

impl SessionHandle {
    /// Steer the running turn: admit a durable `Steer` inbox item, queue it for
    /// injection at the next model step boundary, and record `prompt_steered`
    /// (old `session.steer`). Errors when no turn is running.
    pub fn steer(&self, text: &str) -> SdkResult<SdkEvent> {
        if text.trim().is_empty() {
            return Err(SdkError::config("steer text must not be empty"));
        }
        let inbox = self
            .active_steer
            .lock()
            .map_err(|e| SdkError::internal(e.to_string()))?
            .clone();
        let Some(inbox) = inbox else {
            return Err(
                SdkError::runtime("no active prompt to steer into").with_code("prompt_not_found")
            );
        };
        let id = self.id();
        let item_id = new_inbox_item_id();
        let enqueued = self.with_store(|store| {
            let admission = store
                .inbox_admit(&id, InboxDraft::steer(item_id.clone(), text))
                .map_err(SdkError::from)?;
            Ok(admission.enqueued_event)
        })?;
        if let Some(record) = enqueued {
            self.emit_record(&record);
        }
        inbox.push_item(item_id.clone(), text);
        self.append_event(
            "prompt_steered",
            json!({ "text": text, "inbox_item_id": item_id }),
        )
    }

    /// Admit one durable inbox item before execution (idempotent by item id).
    pub fn inbox_admit(&self, draft: InboxDraft) -> SdkResult<InboxAdmission> {
        let id = self.id();
        let admission =
            self.with_store(|store| store.inbox_admit(&id, draft).map_err(SdkError::from))?;
        if let Some(record) = &admission.enqueued_event {
            self.emit_record(record);
        }
        Ok(admission)
    }

    /// Pending inbox items (invisible to model history until delivered).
    pub fn inbox_pending(&self) -> SdkResult<Vec<InboxItem>> {
        let id = self.id();
        self.with_store(|store| store.inbox_pending(&id).map_err(SdkError::from))
    }

    /// Deliver eligible items at `boundary`, emitting visible + marker events.
    /// Visible deliveries first commit instruction value deltas (W0-04).
    pub fn inbox_deliver(&self, boundary: DeliveryBoundary) -> SdkResult<InboxDelivery> {
        crate::inbox_delivery::deliver_at(self, boundary).map(|outcome| outcome.delivery)
    }

    /// Raw delivery without the instruction-delta prelude.
    pub(crate) fn inbox_deliver_raw(&self, boundary: DeliveryBoundary) -> SdkResult<InboxDelivery> {
        let id = self.id();
        let delivery =
            self.with_store(|store| store.inbox_deliver(&id, boundary).map_err(SdkError::from))?;
        for item in &delivery.items {
            if let Some(visible) = &item.visible_event {
                self.emit_record(visible);
            }
            self.emit_record(&item.event);
        }
        Ok(delivery)
    }

    /// Consume a steer item whose visible `steer_delivered` record the agent
    /// loop already emitted at a step boundary.
    pub(crate) fn mark_inbox_delivered(&self, item_id: &str) -> SdkResult<Option<SdkEvent>> {
        let id = self.id();
        let record = self.with_store(|store| {
            store
                .inbox_mark_delivered(&id, item_id)
                .map_err(SdkError::from)
        })?;
        match record {
            Some(record) => {
                self.emit_record(&record);
                Ok(Some(SdkEvent::from(&record)))
            }
            None => Ok(None),
        }
    }
}
