//! Session durable log follow (spec 0050b): replay after an exclusive
//! sequence, subscribe before replay, emit one sync marker at the captured
//! watermark, and deliver live events (including live-only deltas, seq 0)
//! without replaying them.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use serde_json::json;

use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// One followed session log window.
pub struct SessionLog {
    pub session_id: String,
    /// Exclusive cursor used for replay.
    pub after: u64,
    /// Last durable sequence captured before live forwarding begins.
    pub watermark: u64,
    pub following: bool,
    /// Durable replay (`seq > after`, live-only kinds excluded).
    pub replay: Vec<SdkEvent>,
    /// One sync marker at `watermark` when `following` is true.
    pub sync_marker: Option<SdkEvent>,
    /// Live event receiver (durable events after watermark + live-only seq 0).
    pub live: Option<Receiver<SdkEvent>>,
    subscription: Option<(SessionHandle, u64)>,
}

impl SessionLog {
    /// Durable snapshot: replay followed by the sync marker.
    pub fn snapshot(&self) -> Vec<SdkEvent> {
        let mut out = self.replay.clone();
        if let Some(marker) = &self.sync_marker {
            out.push(marker.clone());
        }
        out
    }

    /// Drain currently buffered live events with `seq > watermark`, plus
    /// ephemeral live-only events (`seq == 0`). Events appended between
    /// subscription and snapshot are suppressed here because replay carried
    /// them already.
    pub fn drain_live(&self) -> Vec<SdkEvent> {
        let Some(rx) = &self.live else {
            return Vec::new();
        };
        let mut out = Vec::new();
        while let Ok(event) = rx.try_recv() {
            if event.seq == 0 || event.seq > self.watermark {
                out.push(event);
            }
        }
        out
    }

    /// Block for one forwarded live event (filtering duplicates); returns
    /// `None` on timeout/disconnect.
    pub fn recv_live(&self, timeout: Duration) -> Option<SdkEvent> {
        let rx = self.live.as_ref()?;
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return None;
            }
            match rx.recv_timeout(remaining) {
                Ok(event) if event.seq == 0 || event.seq > self.watermark => return Some(event),
                Ok(_) => continue,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return None,
            }
        }
    }
}

impl Drop for SessionLog {
    fn drop(&mut self) {
        if let Some((handle, id)) = self.subscription.take()
            && let Ok(mut subs) = handle.log_subscribers.lock()
        {
            subs.retain(|(sub_id, _)| *sub_id != id);
        }
    }
}

/// RAII guard keeping a synchronous log listener registered on a session.
///
/// The listener sees every durable record and ephemeral event exactly once, on
/// the thread that appended it; nothing is buffered for it, so the callback
/// must stay non-blocking. Dropping the guard unregisters it.
pub struct LogListener {
    handle: SessionHandle,
    id: u64,
}

impl std::fmt::Debug for LogListener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LogListener")
            .field("session", &self.handle.id())
            .field("id", &self.id)
            .finish()
    }
}

impl Drop for LogListener {
    fn drop(&mut self) {
        if let Ok(mut subs) = self.handle.log_subscribers.lock() {
            subs.retain(|(sub_id, _)| *sub_id != self.id);
        }
    }
}

/// Build the one-shot `log_sync` marker emitted at a replay watermark.
pub fn log_sync_marker(
    session_id: &str,
    after: u64,
    watermark: u64,
    replay_count: usize,
) -> SdkEvent {
    SdkEvent {
        seq: watermark,
        kind: "log_sync".into(),
        ts: omnicode_kernel::now_ms(),
        session_id: session_id.to_string(),
        agent_id: "main".into(),
        payload: json!({
            "after": after,
            "watermark": watermark,
            "replay_count": replay_count,
            "following": true,
        }),
        hash: String::new(),
    }
}

impl SessionHandle {
    fn register_log(&self, cb: Arc<dyn Fn(SdkEvent) + Send + Sync>) -> SdkResult<u64> {
        let sub_id = self
            .next_log_id
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.log_subscribers
            .lock()
            .map_err(|e| SdkError::internal(e.to_string()))?
            .push((sub_id, cb));
        Ok(sub_id)
    }

    /// Register a synchronous log listener (durable records + ephemeral
    /// events) without a buffer; used by fan-out feeds that encode once.
    pub fn add_log_listener(
        &self,
        cb: Arc<dyn Fn(SdkEvent) + Send + Sync>,
    ) -> SdkResult<LogListener> {
        let id = self.register_log(cb)?;
        Ok(LogListener {
            handle: self.clone(),
            id,
        })
    }

    /// Durable session log surface: verify the session, read durable events
    /// with `seq > after`, and optionally follow live events.
    ///
    /// When `follow` is true the subscriber is registered before replay is
    /// read; the returned snapshot emits exactly one `log_sync` marker at the
    /// captured watermark, and live events after the watermark (plus
    /// live-only deltas with `seq == 0`) arrive on `drain_live`/`recv_live`.
    /// There is no finite history endpoint; callers page with `after`.
    pub fn log_after(&self, after: u64, follow: bool) -> SdkResult<SessionLog> {
        let id = self.id();
        let mut subscription = None;
        let mut live_rx = None;
        if follow {
            let (tx, rx) = std::sync::mpsc::channel::<SdkEvent>();
            let sub_id = self.register_log(Arc::new(move |event| {
                let _ = tx.send(event);
            }))?;
            subscription = Some((self.clone(), sub_id));
            live_rx = Some(rx);
        }
        let records =
            self.with_store(|store| store.events_after(&id, after).map_err(SdkError::from))?;
        let watermark =
            self.with_store(|store| store.log_watermark(&id).map_err(SdkError::from))?;
        let replay: Vec<SdkEvent> = records.iter().map(SdkEvent::from).collect();
        let sync_marker = follow.then(|| log_sync_marker(&id, after, watermark, replay.len()));
        Ok(SessionLog {
            session_id: id,
            after,
            watermark,
            following: follow,
            replay,
            sync_marker,
            live: live_rx,
            subscription,
        })
    }
}
