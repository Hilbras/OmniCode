//! Byte-bounded queue shared by the writer thread and the actor (spec 0054a
//! R2): capacity is measured in bytes, a push accepts a prefix and reports
//! how much fit, and closing wakes every waiter.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};

pub struct ByteQueue {
    state: Mutex<State>,
    ready: Condvar,
}

struct State {
    bytes: VecDeque<u8>,
    capacity: usize,
    closed: bool,
}

impl ByteQueue {
    pub fn new(capacity: usize) -> Self {
        Self {
            state: Mutex::new(State {
                bytes: VecDeque::new(),
                capacity: capacity.max(1),
                closed: false,
            }),
            ready: Condvar::new(),
        }
    }

    pub fn capacity(&self) -> usize {
        self.state.lock().map(|s| s.capacity).unwrap_or(0)
    }

    pub fn len(&self) -> usize {
        self.state.lock().map(|s| s.bytes.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Append as many bytes as fit; returns how many were accepted (0 when
    /// full or closed).
    pub fn push(&self, data: &[u8]) -> usize {
        let Ok(mut state) = self.state.lock() else {
            return 0;
        };
        if state.closed {
            return 0;
        }
        let room = state.capacity.saturating_sub(state.bytes.len());
        let take = room.min(data.len());
        state.bytes.extend(&data[..take]);
        drop(state);
        if take > 0 {
            self.ready.notify_all();
        }
        take
    }

    /// Block until bytes are available or the queue is closed. `None` means
    /// closed and drained.
    pub fn pop_blocking(&self) -> Option<Vec<u8>> {
        let mut state = self.state.lock().ok()?;
        loop {
            if !state.bytes.is_empty() {
                let take = state.bytes.len().min(16 * 1024);
                let chunk: Vec<u8> = state.bytes.drain(..take).collect();
                return Some(chunk);
            }
            if state.closed {
                return None;
            }
            state = self.ready.wait(state).ok()?;
        }
    }

    /// Wake waiters and refuse further pushes (idempotent).
    pub fn close(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.closed = true;
            drop(state);
            self.ready.notify_all();
        }
    }

    pub fn is_closed(&self) -> bool {
        self.state.lock().map(|s| s.closed).unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_accepts_a_prefix_and_close_wakes_the_reader() {
        let queue = ByteQueue::new(4);
        assert_eq!(queue.push(b"abcdef"), 4);
        assert_eq!(queue.push(b"x"), 0);
        assert_eq!(queue.pop_blocking().unwrap(), b"abcd");
        assert_eq!(queue.push(b"xy"), 2);
        queue.close();
        assert_eq!(queue.push(b"z"), 0);
        assert_eq!(queue.pop_blocking().unwrap(), b"xy");
        assert!(queue.pop_blocking().is_none());
    }
}
