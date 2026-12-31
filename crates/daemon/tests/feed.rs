//! Event feed (spec 0025c): one encode per event shared by every subscriber,
//! non-blocking publication, per-connection bounded queues and independent
//! overflow eviction.

use std::sync::Arc;
use std::time::Duration;

use omnicode_daemon::feed::{EventFeed, SubscriberOverflowError, is_internal};
use omnicode_sdk::events::SdkEvent;
use serde_json::{Value, json};

fn event(seq: u64, kind: &str) -> SdkEvent {
    SdkEvent {
        seq,
        kind: kind.into(),
        ts: 1,
        session_id: "s-1".into(),
        agent_id: "main".into(),
        payload: json!({ "kind": kind }),
        hash: String::new(),
    }
}

fn next<T>(rx: &mut tokio::sync::mpsc::Receiver<T>) -> T {
    rx.blocking_recv().expect("frame")
}

fn empty<T>(rx: &mut tokio::sync::mpsc::Receiver<T>) -> bool {
    matches!(
        rx.try_recv(),
        Err(tokio::sync::mpsc::error::TryRecvError::Empty)
    )
}

fn live(
    feed: &EventFeed,
    id: u64,
    kinds: Vec<String>,
) -> (
    omnicode_daemon::feed::SubscriberQueue,
    tokio::sync::mpsc::Receiver<Arc<omnicode_daemon::feed::EncodedFrame>>,
    tokio::sync::mpsc::UnboundedReceiver<SubscriberOverflowError>,
    Option<omnicode_daemon::feed::Subscription>,
) {
    let (queue, rx, fail) = feed.new_queue(id);
    let subscription = feed.subscribe(&queue, "s-1", kinds);
    feed.release(&subscription, 0).expect("release");
    (queue, rx, fail, Some(subscription))
}

#[test]
fn publish_encodes_once_and_shares_the_frame() {
    let feed = EventFeed::new();
    assert_eq!(feed.capacity(), 4096);
    let (_queue_a, mut rx_a, _fail_a, _sub_a) = live(&feed, 1, vec![]);
    let (_queue_b, mut rx_b, _fail_b, _sub_b) = live(&feed, 2, vec![]);

    for seq in 1..=3 {
        feed.publish("s-1", &event(seq, "assistant_message"));
    }
    let a: Vec<_> = (0..3).map(|_| next(&mut rx_a)).collect();
    let b: Vec<_> = (0..3).map(|_| next(&mut rx_b)).collect();
    for (a, b) in a.iter().zip(&b) {
        // Same allocation: one JSON encode, shared by both subscribers.
        assert!(Arc::ptr_eq(a, b));
        let frame: Value = serde_json::from_str(&a.json).expect("frame is JSON");
        assert_eq!(frame["type"], "event");
        assert_eq!(frame["session_id"], "s-1");
        assert_eq!(frame["event"]["seq"], a.seq);
    }
    assert_eq!(feed.encoded(), 3);
    assert_eq!(feed.subscriber_count("s-1"), 2);
}

#[test]
fn nothing_is_encoded_without_subscribers() {
    let feed = EventFeed::new();
    for seq in 1..=5 {
        feed.publish("s-1", &event(seq, "assistant_message"));
        feed.publish("s-other", &event(seq, "tool_call"));
    }
    assert_eq!(feed.encoded(), 0);

    // A subscriber in catch-up mode still counts (it is buffering).
    let (queue, _rx, _fail) = feed.new_queue(7);
    let _subscription = feed.subscribe(&queue, "s-1", vec![]);
    feed.publish("s-1", &event(6, "tool_call"));
    assert_eq!(feed.encoded(), 1);
}

#[test]
fn overflow_evicts_only_the_slow_subscriber() {
    let feed = EventFeed::with_capacity(2);
    let (_fast_queue, mut fast, _fast_fail, _fast_sub) = live(&feed, 1, vec![]);
    let (_slow_queue, mut slow, mut slow_fail, _slow_sub) = live(&feed, 2, vec![]);
    assert_eq!(feed.subscriber_count("s-1"), 2);

    // The slow subscriber never drains; the fast one reads as it goes.
    for seq in 1..=5 {
        feed.publish("s-1", &event(seq, "assistant_message"));
        let frame = next(&mut fast);
        assert_eq!(frame.seq, seq);
    }
    let failure = slow_fail.blocking_recv().expect("overflow failure");
    assert_eq!(
        failure,
        SubscriberOverflowError {
            subscriber: 2,
            session_id: "s-1".into(),
            capacity: 2,
        }
    );
    assert!(failure.to_string().contains("exceeded 2 queued events"));

    // Accepted frames drain before the failure surfaces, then nothing more.
    assert_eq!(next(&mut slow).seq, 1);
    assert_eq!(next(&mut slow).seq, 2);
    assert!(empty(&mut slow));

    // The healthy subscriber keeps receiving; publication never stopped.
    assert_eq!(feed.subscriber_count("s-1"), 1);
    feed.publish("s-1", &event(6, "tool_call"));
    assert_eq!(next(&mut fast).seq, 6);
    assert!(empty(&mut slow));
}

#[test]
fn catch_up_buffer_respects_the_replay_watermark() {
    let feed = EventFeed::new();
    let (queue, mut rx, _fail) = feed.new_queue(1);
    let subscription = feed.subscribe(&queue, "s-1", vec![]);
    // Live frames published while the caller replays durable history.
    feed.publish("s-1", &event(1, "prompt_submitted"));
    feed.publish("s-1", &event(2, "prompt_submitted"));
    feed.publish("s-1", &event(0, "assistant_delta"));
    assert!(empty(&mut rx));

    // Watermark 1: seq 1 was replayed by the caller; seq 2 and the
    // ephemeral delta were not and are delivered in publication order.
    feed.release(&subscription, 1).expect("release");
    assert_eq!(next(&mut rx).seq, 2);
    let delta = next(&mut rx);
    assert_eq!(delta.seq, 0);
    assert_eq!(&*delta.kind, "assistant_delta");
    assert!(empty(&mut rx));
}

#[test]
fn release_fails_when_the_queue_is_already_full() {
    let feed = EventFeed::with_capacity(1);
    let (queue, mut rx, mut fail) = feed.new_queue(3);
    // Live delivery fills the queue; re-subscribing enters catch-up mode.
    let first = feed.subscribe(&queue, "s-1", vec![]);
    feed.release(&first, 0).expect("release");
    feed.publish("s-1", &event(1, "tool_call"));
    let second = feed.subscribe(&queue, "s-1", vec![]);
    feed.publish("s-1", &event(0, "assistant_delta"));
    // Handing the buffered frame to a full queue evicts the subscriber.
    let failure = feed.release(&second, 0).expect_err("overflow");
    assert_eq!(failure.subscriber, 3);
    assert_eq!(fail.try_recv().expect("failure signal").capacity, 1);
    assert_eq!(next(&mut rx).seq, 1);
    assert!(empty(&mut rx));
    assert_eq!(feed.subscriber_count("s-1"), 0);
}

#[test]
fn kind_filter_always_passes_ephemeral_events() {
    let feed = EventFeed::new();
    let (_queue, mut rx, _fail, _sub) = live(&feed, 1, vec!["tool_call".into()]);
    feed.publish("s-1", &event(5, "assistant_message"));
    assert!(empty(&mut rx));
    feed.publish("s-1", &event(0, "assistant_delta"));
    assert_eq!(&*next(&mut rx).kind, "assistant_delta");
    feed.publish("s-1", &event(6, "tool_call"));
    assert_eq!(&*next(&mut rx).kind, "tool_call");
    assert!(empty(&mut rx));
}

#[test]
fn internal_events_never_reach_a_queue() {
    assert!(is_internal("internal_retry"));
    assert!(!is_internal("log_sync"));
    let feed = EventFeed::new();
    let (_queue, mut rx, _fail, _sub) = live(&feed, 1, vec![]);
    feed.publish("s-1", &event(1, "internal_retry"));
    assert_eq!(feed.encoded(), 0);
    assert!(empty(&mut rx));
}

#[test]
fn dropping_a_subscription_and_a_connection_clean_up() {
    let feed = EventFeed::new();
    let (queue_a, _rx_a, _fail_a, sub_a) = live(&feed, 1, vec![]);
    let (_queue_b, _rx_b, _fail_b, _sub_b) = live(&feed, 2, vec![]);
    drop(sub_a);
    drop(queue_a);
    assert_eq!(feed.subscriber_count("s-1"), 1);
    feed.remove_connection(2);
    assert_eq!(feed.subscriber_count("s-1"), 0);
}

#[test]
fn publication_does_not_block_on_a_stuck_publisher() {
    let feed = EventFeed::with_capacity(1);
    let (_queue, _rx, _fail, _sub) = live(&feed, 1, vec![]);
    let started = std::time::Instant::now();
    for seq in 0..10_000 {
        feed.publish("s-1", &event(seq, "assistant_message"));
    }
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "publish must never wait on a subscriber"
    );
}
