//! Server-scoped event feed (spec 0025c): every session event is filtered and
//! encoded exactly once, then the shared immutable frame is offered — without
//! ever blocking the publisher — to each subscribed connection's bounded queue.
//! A queue that overflows is evicted on its own with a `SubscriberOverflowError`;
//! healthy subscribers and the publishing thread are unaffected.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use omnicode_sdk::events::SdkEvent;
use serde::Serialize;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

/// Accepted frames per connection before that connection is evicted.
pub const FEED_QUEUE_CAPACITY: usize = 4096;

/// Event kinds never offered to subscribers (internal bookkeeping).
pub const INTERNAL_KINDS: &[&str] = &[];

/// Server-side filter: internal events never reach a subscriber queue.
pub fn is_internal(kind: &str) -> bool {
    kind.starts_with("internal_") || INTERNAL_KINDS.contains(&kind)
}

/// A subscriber's bounded queue overflowed; it was removed from the feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriberOverflowError {
    pub subscriber: u64,
    pub session_id: String,
    pub capacity: usize,
}

impl fmt::Display for SubscriberOverflowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "subscriber {} exceeded {} queued events on session {} and was disconnected",
            self.subscriber, self.capacity, self.session_id
        )
    }
}

impl std::error::Error for SubscriberOverflowError {}

/// One encoded event frame, shared by every subscriber that receives it.
#[derive(Debug, Clone)]
pub struct EncodedFrame {
    pub session_id: Arc<str>,
    pub kind: Arc<str>,
    pub seq: u64,
    pub json: Arc<str>,
}

#[derive(Serialize)]
#[serde(tag = "type", rename = "event")]
struct EventRef<'a> {
    session_id: &'a str,
    event: &'a SdkEvent,
}

impl EncodedFrame {
    /// The single encode per published event (borrowing, no event clone).
    pub fn encode(session_id: &str, event: &SdkEvent) -> Self {
        let json = crate::contract::encode_or_fallback(&EventRef { session_id, event });
        Self {
            session_id: Arc::from(session_id),
            kind: Arc::from(event.kind.as_str()),
            seq: event.seq,
            json: Arc::from(json),
        }
    }

    /// Whether a subscriber asking for `kinds` receives this frame: an empty
    /// `kinds` takes everything and ephemeral events (`seq == 0`) always pass,
    /// matching the replay filter.
    pub fn matches(&self, kinds: &[String]) -> bool {
        self.seq == 0 || kinds.is_empty() || kinds.iter().any(|kind| kind.as_str() == &*self.kind)
    }
}

/// One connection's bounded queue plus its terminal failure signal.
pub struct SubscriberQueue {
    pub id: u64,
    tx: mpsc::Sender<Arc<EncodedFrame>>,
    fail: UnboundedSender<SubscriberOverflowError>,
}

enum CatchUp {
    /// Collecting live frames while the caller replays durable history.
    Buffering(Vec<Arc<EncodedFrame>>),
    Live,
}

struct Entry {
    conn_id: u64,
    kinds: Vec<String>,
    catch_up: CatchUp,
    tx: mpsc::Sender<Arc<EncodedFrame>>,
    fail: UnboundedSender<SubscriberOverflowError>,
}

struct Inner {
    capacity: usize,
    sessions: Mutex<HashMap<String, Vec<Entry>>>,
    encoded: AtomicU64,
}

/// A session subscription; dropping it removes the subscriber from the feed.
#[derive(Debug)]
pub struct Subscription {
    feed: EventFeed,
    session_id: String,
    conn_id: u64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.feed.remove(self.conn_id, &self.session_id);
    }
}

/// Clonable, server-scoped feed shared by session runtimes and connections.
#[derive(Clone)]
pub struct EventFeed {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for EventFeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sessions = self.lock().len();
        f.debug_struct("EventFeed")
            .field("capacity", &self.inner.capacity)
            .field("sessions", &sessions)
            .field("encoded", &self.encoded())
            .finish()
    }
}

impl Default for EventFeed {
    fn default() -> Self {
        Self::new()
    }
}

impl EventFeed {
    pub fn new() -> Self {
        Self::with_capacity(FEED_QUEUE_CAPACITY)
    }

    /// Feed whose per-connection queues hold `capacity` frames (tests use small values).
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            inner: Arc::new(Inner {
                capacity: capacity.max(1),
                sessions: Mutex::new(HashMap::new()),
                encoded: AtomicU64::new(0),
            }),
        }
    }

    pub fn capacity(&self) -> usize {
        self.inner.capacity
    }

    /// How many events have been encoded (zero while nobody subscribes).
    pub fn encoded(&self) -> u64 {
        self.inner.encoded.load(Ordering::Relaxed)
    }

    /// Create a connection's bounded queue, its receiver and failure signal.
    #[allow(clippy::type_complexity)]
    pub fn new_queue(
        &self,
        id: u64,
    ) -> (
        SubscriberQueue,
        mpsc::Receiver<Arc<EncodedFrame>>,
        UnboundedReceiver<SubscriberOverflowError>,
    ) {
        let (tx, rx) = mpsc::channel(self.inner.capacity);
        let (fail, fail_rx) = mpsc::unbounded_channel();
        (SubscriberQueue { id, tx, fail }, rx, fail_rx)
    }

    /// Begin a subscription in catch-up mode: live frames are buffered while
    /// the caller replays durable history, then [`Self::release`] hands over.
    pub fn subscribe(
        &self,
        queue: &SubscriberQueue,
        session_id: &str,
        kinds: Vec<String>,
    ) -> Subscription {
        {
            let mut sessions = self.lock();
            let entry = Entry {
                conn_id: queue.id,
                kinds,
                catch_up: CatchUp::Buffering(Vec::new()),
                tx: queue.tx.clone(),
                fail: queue.fail.clone(),
            };
            match sessions.get_mut(session_id) {
                Some(entries) => {
                    entries.retain(|existing| existing.conn_id != queue.id);
                    entries.push(entry);
                }
                None => {
                    sessions.insert(session_id.to_string(), vec![entry]);
                }
            }
        }
        Subscription {
            feed: self.clone(),
            session_id: session_id.to_string(),
            conn_id: queue.id,
        }
    }

    /// Finish catch-up at `watermark`: buffered durable frames at or below the
    /// watermark were already replayed by the caller and are dropped; the rest
    /// enter the bounded queue. Fails when the queue is full (subscriber evicted).
    pub fn release(
        &self,
        subscription: &Subscription,
        watermark: u64,
    ) -> Result<(), SubscriberOverflowError> {
        let mut sessions = self.lock();
        let overflow = SubscriberOverflowError {
            subscriber: subscription.conn_id,
            session_id: subscription.session_id.clone(),
            capacity: self.inner.capacity,
        };
        let Some(entries) = sessions.get_mut(&subscription.session_id) else {
            return Err(overflow);
        };
        let mut full = false;
        for entry in entries.iter_mut() {
            if entry.conn_id != subscription.conn_id {
                continue;
            }
            let CatchUp::Buffering(buffer) = &mut entry.catch_up else {
                continue;
            };
            let buffer = std::mem::take(buffer);
            for frame in buffer {
                if frame.seq != 0 && frame.seq <= watermark {
                    continue;
                }
                if entry.tx.try_send(frame).is_err() {
                    full = true;
                    break;
                }
            }
            if !full {
                entry.catch_up = CatchUp::Live;
            }
        }
        if full {
            evict(
                &mut sessions,
                subscription.conn_id,
                &subscription.session_id,
                self.inner.capacity,
            );
            return Err(overflow);
        }
        Ok(())
    }

    /// Filter, encode once and offer to every subscriber of `session_id`.
    /// Never blocks and never panics; called on the publishing thread.
    pub fn publish(&self, session_id: &str, event: &SdkEvent) {
        if is_internal(&event.kind) {
            return;
        }
        let mut sessions = self.lock();
        let Some(entries) = sessions.get_mut(session_id) else {
            return;
        };
        entries.retain(|entry| !entry.tx.is_closed());
        if entries.is_empty() {
            return;
        }
        self.inner.encoded.fetch_add(1, Ordering::Relaxed);
        let frame = Arc::new(EncodedFrame::encode(session_id, event));
        let mut evicted: Vec<u64> = Vec::new();
        for entry in entries.iter_mut() {
            if !frame.matches(&entry.kinds) {
                continue;
            }
            let overflow = match &mut entry.catch_up {
                CatchUp::Buffering(buffer) => {
                    if buffer.len() >= self.inner.capacity {
                        true
                    } else {
                        buffer.push(frame.clone());
                        false
                    }
                }
                CatchUp::Live => !matches!(entry.tx.try_send(frame.clone()), Ok(())),
            };
            if overflow && !evicted.contains(&entry.conn_id) {
                evicted.push(entry.conn_id);
            }
        }
        for conn_id in evicted {
            evict(&mut sessions, conn_id, session_id, self.inner.capacity);
        }
    }

    /// Remove one `(connection, session)` subscription.
    pub fn remove(&self, conn_id: u64, session_id: &str) {
        let mut sessions = self.lock();
        if let Some(entries) = sessions.get_mut(session_id) {
            entries.retain(|entry| entry.conn_id != conn_id);
            if entries.is_empty() {
                sessions.remove(session_id);
            }
        }
    }

    /// Remove every subscription of a disconnected connection.
    pub fn remove_connection(&self, conn_id: u64) {
        let mut sessions = self.lock();
        for entries in sessions.values_mut() {
            entries.retain(|entry| entry.conn_id != conn_id);
        }
        sessions.retain(|_, entries| !entries.is_empty());
    }

    /// Remove every subscription to a session that is no longer served.
    pub fn remove_session(&self, session_id: &str) {
        self.lock().remove(session_id);
    }

    pub fn subscriber_count(&self, session_id: &str) -> usize {
        self.lock().get(session_id).map(Vec::len).unwrap_or(0)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<Entry>>> {
        self.inner
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }
}

/// Evict one connection: drop all of its entries and fail it with
/// `SubscriberOverflowError`; accepted frames still drain before the failure.
fn evict(
    sessions: &mut HashMap<String, Vec<Entry>>,
    conn_id: u64,
    session_id: &str,
    capacity: usize,
) {
    let error = SubscriberOverflowError {
        subscriber: conn_id,
        session_id: session_id.to_string(),
        capacity,
    };
    for entries in sessions.values_mut() {
        entries.retain(|entry| {
            if entry.conn_id != conn_id {
                return true;
            }
            let _ = entry.fail.send(error.clone());
            false
        });
    }
    sessions.retain(|_, entries| !entries.is_empty());
}
