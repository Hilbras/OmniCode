//! Streaming Server-Sent Events response wrapper (spec 0046b: idle watchdog).
//!
//! The watchdog aborts a stream that produces no substantive data for the
//! configured window. Keepalive/comment-only chunks do not extend the window.

use std::time::{Duration, Instant};

use tokio::time::timeout;

use crate::policy::EgressError;
use crate::sse::{SseDecoder, SseEvent};

/// Streaming Server-Sent Events response.
pub struct SseStream {
    response: reqwest::Response,
    decoder: SseDecoder,
    finished: bool,
    pending: Vec<SseEvent>,
    idle_timeout: Duration,
}

impl SseStream {
    pub(crate) fn new(response: reqwest::Response, idle_timeout: Duration) -> Self {
        Self {
            response,
            decoder: SseDecoder::new(),
            finished: false,
            pending: Vec::new(),
            idle_timeout,
        }
    }

    /// Next SSE event, or `None` at end of stream.
    pub async fn next_event(&mut self) -> Result<Option<SseEvent>, EgressError> {
        if let Some(ev) = self.pending.first().cloned() {
            self.pending.remove(0);
            return Ok(Some(ev));
        }
        let mut deadline = Instant::now() + self.idle_timeout;
        loop {
            if self.finished {
                let rest = self.decoder.finish();
                self.pending = rest;
                self.finished = true;
                if self.pending.is_empty() {
                    return Ok(None);
                }
                return Ok(Some(self.pending.remove(0)));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(self.stalled());
            }
            let next = timeout(remaining, self.response.chunk()).await;
            match next {
                Ok(Ok(Some(chunk))) => {
                    if !is_keepalive_chunk(&chunk) {
                        deadline = Instant::now() + self.idle_timeout;
                    }
                    let events =
                        self.decoder
                            .try_feed(&chunk)
                            .map_err(|_| EgressError::BodyTooLarge {
                                limit: crate::sse::MAX_SSE_BUFFER_BYTES,
                            })?;
                    if !events.is_empty() {
                        self.pending = events;
                        return Ok(Some(self.pending.remove(0)));
                    }
                }
                Ok(Ok(None)) => {
                    self.finished = true;
                }
                Ok(Err(e)) => return Err(EgressError::Request(e.to_string())),
                Err(_) => return Err(self.stalled()),
            }
        }
    }

    fn stalled(&self) -> EgressError {
        EgressError::StreamStalled {
            timeout_ms: self.idle_timeout.as_millis() as u64,
        }
    }
}

/// Comment/blank/keepalive-only chunk: every non-empty line starts with ':'.
fn is_keepalive_chunk(chunk: &[u8]) -> bool {
    let mut saw_line = false;
    for line in chunk.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let trimmed = line
            .iter()
            .skip_while(|byte| **byte == b' ' || **byte == b'\t')
            .copied()
            .collect::<Vec<u8>>();
        if trimmed.is_empty() {
            continue;
        }
        saw_line = true;
        if trimmed.first() != Some(&b':') {
            return false;
        }
    }
    saw_line
}
