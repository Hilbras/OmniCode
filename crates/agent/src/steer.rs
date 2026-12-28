//! Mid-turn steer inbox: user messages queued while a turn runs, injected at
//! the next model-step boundary (old machine `input.steer` → notifications
//! drained before the next request).

use std::sync::{Arc, Mutex};

/// One steered message; carries the durable inbox item id when admitted
/// through the session inbox (spec 0050a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteerMessage {
    pub item_id: Option<String>,
    pub text: String,
}

/// Shared inbox for messages steered into the running turn.
#[derive(Debug, Clone, Default)]
pub struct SteerInbox {
    inner: Arc<Mutex<Vec<SteerMessage>>>,
    notify: Arc<tokio::sync::Notify>,
}

impl SteerInbox {
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue one steered message (empty/whitespace text is ignored).
    pub fn push(&self, text: impl Into<String>) {
        self.push_message(None, text);
    }

    /// Queue one durable-inbox-backed steer message (empty text is ignored).
    pub fn push_item(&self, item_id: impl Into<String>, text: impl Into<String>) {
        self.push_message(Some(item_id.into()), text);
    }

    fn push_message(&self, item_id: Option<String>, text: impl Into<String>) {
        let text = text.into();
        if text.trim().is_empty() {
            return;
        }
        if let Ok(mut guard) = self.inner.lock() {
            guard.push(SteerMessage { item_id, text });
        }
        self.notify.notify_one();
    }

    /// Signal fired whenever new steer text is queued (WaitFor ends early).
    pub fn notify_handle(&self) -> Arc<tokio::sync::Notify> {
        self.notify.clone()
    }

    /// Whether any steered text is waiting for the next step boundary.
    pub fn has_pending(&self) -> bool {
        self.inner.lock().map(|g| !g.is_empty()).unwrap_or(false)
    }

    /// Take every pending steered message in arrival order.
    pub fn drain_messages(&self) -> Vec<SteerMessage> {
        self.inner
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }

    /// Take every pending steered message text in arrival order.
    pub fn drain(&self) -> Vec<String> {
        self.drain_messages().into_iter().map(|m| m.text).collect()
    }

    /// Whether two handles share the same inbox (identity check: used to clear
    /// only the turn's own inbox when an older worker winds down).
    pub fn same(&self, other: &SteerInbox) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_drains_in_order_and_ignores_blank() {
        let inbox = SteerInbox::new();
        assert!(!inbox.has_pending());
        inbox.push("first");
        inbox.push("   ");
        inbox.push_item("inbox-2", "second");
        assert!(inbox.has_pending());
        assert_eq!(
            inbox.drain_messages(),
            vec![
                SteerMessage {
                    item_id: None,
                    text: "first".to_string(),
                },
                SteerMessage {
                    item_id: Some("inbox-2".into()),
                    text: "second".to_string(),
                },
            ]
        );
        assert!(!inbox.has_pending());
    }
}
