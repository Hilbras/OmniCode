//! Delivery boundary helper (spec 0050b): commit instruction value deltas
//! immediately before visible inbox delivery so the delivered prompt never
//! runs against a stale instruction baseline (W0-04 + inbox).

use omnicode_session::inbox::{DeliveryBoundary, InboxDelivery, select_delivery};

use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Outcome of one instruction-synchronised boundary delivery.
#[derive(Debug, Clone)]
pub struct BoundaryDelivery {
    /// `instructions_updated` event committed immediately before delivery, if
    /// instructions changed (or the initial baseline was written).
    pub instruction_event: Option<SdkEvent>,
    pub delivery: InboxDelivery,
}

/// Sync instruction deltas (when a visible item will be delivered) and then
/// deliver eligible inbox items at `boundary`. The wire order is always
/// `instructions_updated? -> visible message -> inbox_delivered`.
pub fn deliver_at(
    handle: &SessionHandle,
    boundary: DeliveryBoundary,
) -> SdkResult<BoundaryDelivery> {
    let pending = handle.inbox_pending()?;
    let selected = select_delivery(&pending, boundary);
    let has_visible = selected
        .iter()
        .any(|index| pending[*index].kind.is_visible());
    let instruction_event = if has_visible {
        let config = omnicode_config::read_file(&handle.home().join("config.toml"))
            .map_err(|e| SdkError::config(e.to_string()))?
            .unwrap_or_default();
        crate::instruction_delta::sync_before_delivery(handle, &config, &handle.options.cwd, None)?
    } else {
        None
    };
    let delivery = handle.inbox_deliver_raw(boundary)?;
    Ok(BoundaryDelivery {
        instruction_event,
        delivery,
    })
}

impl SessionHandle {
    /// Deliver eligible inbox items at `boundary`, committing instruction
    /// deltas first when a visible message is about to be delivered.
    pub fn deliver_inbox(&self, boundary: DeliveryBoundary) -> SdkResult<BoundaryDelivery> {
        deliver_at(self, boundary)
    }
}
