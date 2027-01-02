//! Raw replay tail (spec 0054a R5): the last N bytes of output with absolute
//! byte offsets so a late observer can replay from an offset, plus an
//! explicit truncation marker when the requested offset is older than the
//! tail.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::limits::REPLAY_BYTES;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReplayRead {
    /// Bytes from `offset` (or from the oldest kept byte when truncated).
    pub data: Vec<u8>,
    /// Absolute offset of the first byte in `data`.
    pub start_offset: u64,
    /// Absolute offset just past `data`.
    pub next_offset: u64,
    /// The requested offset was older than the tail and `data` starts later.
    pub truncated: bool,
    /// Total bytes ever published.
    pub end_offset: u64,
}

pub struct ReplayTail {
    bytes: Vec<u8>,
    capacity: usize,
    /// Absolute offset of `bytes[0]`.
    start_offset: u64,
    /// Absolute offset just past the last byte.
    end_offset: u64,
}

impl ReplayTail {
    pub fn new(capacity: usize) -> Self {
        Self {
            bytes: Vec::new(),
            capacity: capacity.max(1),
            start_offset: 0,
            end_offset: 0,
        }
    }

    pub fn default_capacity() -> Self {
        Self::new(REPLAY_BYTES)
    }

    pub fn end_offset(&self) -> u64 {
        self.end_offset
    }

    pub fn start_offset(&self) -> u64 {
        self.start_offset
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn push(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        self.end_offset += data.len() as u64;
        if data.len() >= self.capacity {
            // Keep only the newest `capacity` bytes.
            self.bytes.clear();
            self.bytes
                .extend_from_slice(&data[data.len() - self.capacity..]);
            self.start_offset = self.end_offset - self.bytes.len() as u64;
            return;
        }
        self.bytes.extend_from_slice(data);
        if self.bytes.len() > self.capacity {
            let drop = self.bytes.len() - self.capacity;
            self.bytes.drain(..drop);
            self.start_offset += drop as u64;
        }
    }

    /// Read from an absolute offset; an offset ahead of the tail is clamped to
    /// `end_offset`, an offset older than the tail reports `truncated`.
    pub fn read_from(&self, offset: u64) -> ReplayRead {
        let end_offset = self.end_offset;
        if offset >= end_offset {
            return ReplayRead {
                data: Vec::new(),
                start_offset: end_offset,
                next_offset: end_offset,
                truncated: false,
                end_offset,
            };
        }
        let truncated = offset < self.start_offset;
        let start = offset.max(self.start_offset);
        let index = (start - self.start_offset) as usize;
        let data = self.bytes[index..].to_vec();
        ReplayRead {
            data,
            start_offset: start,
            next_offset: end_offset,
            truncated,
            end_offset,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_keeps_absolute_offsets_and_marks_truncation() {
        let mut tail = ReplayTail::new(8);
        tail.push(b"abc");
        assert_eq!(tail.start_offset(), 0);
        assert_eq!(tail.end_offset(), 3);
        let read = tail.read_from(0);
        assert_eq!(read.data, b"abc");
        assert!(!read.truncated);

        tail.push(b"defghij"); // 10 bytes total, capacity 8
        assert_eq!(tail.end_offset(), 10);
        assert_eq!(tail.start_offset(), 2);
        assert_eq!(tail.len(), 8);
        let all = tail.read_from(0);
        assert!(all.truncated);
        assert_eq!(all.start_offset, 2);
        assert_eq!(all.data, b"cdefghij");
        let from_5 = tail.read_from(5);
        assert!(!from_5.truncated);
        assert_eq!(from_5.data, b"fghij");
        let ahead = tail.read_from(99);
        assert!(ahead.data.is_empty());
        assert_eq!(ahead.next_offset, 10);

        // A single push larger than the capacity keeps its tail only.
        tail.push(b"0123456789ABCDEF");
        assert_eq!(tail.len(), 8);
        assert_eq!(tail.end_offset(), 26);
        assert_eq!(tail.read_from(0).data, b"89ABCDEF");
    }
}
