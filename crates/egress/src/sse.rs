//! Incremental Server-Sent Events decoder.
//!
//! Handles chunk splits (including multi-byte UTF-8), CRLF, comments, and
//! multi-line `data:` fields. Callers feed bytes and receive complete events.

/// One decoded SSE event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    /// `event:` field, when present.
    pub event: Option<String>,
    /// `id:` field, when present (used for `Last-Event-ID` reconnects).
    pub id: Option<String>,
    /// `data:` lines joined with `\n`.
    pub data: String,
}

impl SseEvent {
    /// True for the OpenAI-style stream terminator.
    pub fn is_done(&self) -> bool {
        self.data.trim() == "[DONE]"
    }
}

/// Incremental SSE decoder (bytes in, events out).
#[derive(Debug, Default)]
pub struct SseDecoder {
    buf: Vec<u8>,
    event: Option<String>,
    id: Option<String>,
    data: Vec<String>,
}

impl SseDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a chunk of bytes; returns every event completed by this chunk.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(pos) = self.buf.iter().position(|b| *b == b'\n') {
            let mut line: Vec<u8> = self.buf.drain(..=pos).collect();
            line.pop(); // '\n'
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            let text = String::from_utf8_lossy(&line).into_owned();
            self.line(&text, &mut out);
        }
        out
    }

    /// Flush any trailing line + pending event at end of stream.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        if !self.buf.is_empty() {
            let mut line = std::mem::take(&mut self.buf);
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            let text = String::from_utf8_lossy(&line).into_owned();
            self.line(&text, &mut out);
        }
        self.dispatch(&mut out);
        out
    }

    fn line(&mut self, line: &str, out: &mut Vec<SseEvent>) {
        if line.is_empty() {
            self.dispatch(out);
            return;
        }
        if line.starts_with(':') {
            return; // comment / keep-alive
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = Some(value.to_string()),
            "id" => {
                if !value.contains('\0') {
                    self.id = Some(value.to_string());
                }
            }
            "data" => self.data.push(value.to_string()),
            _ => {} // retry ignored
        }
    }

    fn dispatch(&mut self, out: &mut Vec<SseEvent>) {
        if self.data.is_empty() && self.event.is_none() && self.id.is_none() {
            return;
        }
        let data = self.data.join("\n");
        let event = self.event.take();
        let id = self.id.take();
        self.data.clear();
        out.push(SseEvent { event, id, data });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_split_chunks_and_crlf() {
        let mut d = SseDecoder::new();
        let mut events = Vec::new();
        events.extend(d.feed(b"event: message\r\ndata: {\"a\":"));
        events.extend(d.feed(b"1}\r\n\r\ndata: second\n\n"));
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(events[0].data, "{\"a\":1}");
        assert_eq!(events[1].event, None);
        assert_eq!(events[1].data, "second");
    }

    #[test]
    fn multiline_data_comments_and_done() {
        let mut d = SseDecoder::new();
        let events = d.feed(b": keep-alive\nid: 7\ndata: line1\ndata: line2\n\ndata: [DONE]\n\n");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].data, "line1\nline2");
        assert_eq!(events[0].id.as_deref(), Some("7"));
        assert!(events[1].is_done());
    }

    #[test]
    fn finish_flushes_trailing_event_and_utf8() {
        let mut d = SseDecoder::new();
        let bytes = "data: héllo\n\ndata: tail".as_bytes();
        let mut events = d.feed(&bytes[..9]); // splits inside multi-byte char
        events.extend(d.feed(&bytes[9..]));
        events.extend(d.finish());
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].data, "héllo");
        assert_eq!(events[1].data, "tail");
    }
}
