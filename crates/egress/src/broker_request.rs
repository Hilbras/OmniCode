//! Broker request parsing and proxy error responses.

use std::io::{Read, Write};
use std::net::TcpStream;

use crate::broker::{host_restriction_denial_copy, valid_header_name};

const MAX_HEADER_BYTES: usize = 64 * 1024;

pub(crate) struct ProxyError {
    status: u16,
    reason: &'static str,
    message: String,
    extra_headers: Vec<(&'static str, &'static str)>,
}

impl ProxyError {
    pub(crate) fn new(status: u16, reason: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            reason,
            message: message.into(),
            extra_headers: Vec::new(),
        }
    }

    pub(crate) fn bad_request(message: impl Into<String>) -> Self {
        Self::new(400, "Bad Request", message)
    }

    pub(crate) fn unauthorized() -> Self {
        let mut error = Self::new(
            407,
            "Proxy Authentication Required",
            "proxy authentication required",
        );
        error
            .extra_headers
            .push(("Proxy-Authenticate", "Basic realm=\"omnicode\""));
        error
    }

    pub(crate) fn forbidden(host: &str, allowed: &[String]) -> Self {
        let mut message = format!(
            "host {host} is not allowed by the exec policy (allowed hosts: {})",
            allowed.join(", ")
        );
        message.push('\n');
        message.push_str(&host_restriction_denial_copy(allowed));
        Self::new(403, "Forbidden", message)
    }

    pub(crate) fn bad_gateway(message: impl Into<String>) -> Self {
        Self::new(502, "Bad Gateway", message)
    }

    pub(crate) fn write_to(&self, stream: &mut TcpStream) {
        let body = self.message.as_bytes();
        let mut head = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n",
            self.status,
            self.reason,
            body.len()
        );
        for (name, value) in &self.extra_headers {
            head.push_str(name);
            head.push_str(": ");
            head.push_str(value);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(body);
        let _ = stream.flush();
    }
}

pub(crate) struct ParsedRequest {
    pub(crate) method: String,
    pub(crate) target: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
}

pub(crate) fn read_request(
    stream: &mut TcpStream,
    max_body: usize,
) -> Result<ParsedRequest, ProxyError> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if buffer.len() > MAX_HEADER_BYTES {
            return Err(ProxyError::new(
                431,
                "Request Header Fields Too Large",
                "request headers too large",
            ));
        }
        let read = stream
            .read(&mut chunk)
            .map_err(|e| ProxyError::bad_request(format!("read request: {e}")))?;
        if read == 0 {
            return Err(ProxyError::bad_request("empty request"));
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break position;
        }
    };
    let head_bytes = &buffer[..header_end];
    if !head_bytes.is_ascii() {
        return Err(ProxyError::bad_request("request headers must be ASCII"));
    }
    let head = String::from_utf8_lossy(head_bytes);
    let mut lines = head.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| ProxyError::bad_request("missing request line"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| ProxyError::bad_request("missing method"))?
        .to_string();
    let target = parts
        .next()
        .ok_or_else(|| ProxyError::bad_request("missing target"))?
        .to_string();
    let version = parts
        .next()
        .ok_or_else(|| ProxyError::bad_request("missing HTTP version"))?;
    if parts.next().is_some() || !version.starts_with("HTTP/1.") {
        return Err(ProxyError::bad_request("malformed request line"));
    }
    if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(ProxyError::bad_request("invalid HTTP method"));
    }
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(ProxyError::bad_request("malformed header line"));
        };
        if !valid_header_name(name.trim()) {
            return Err(ProxyError::bad_request("invalid header name"));
        }
        let value = value.trim();
        // Reject bare CR/LF and other control characters: they would smuggle
        // extra headers or a second request past the broker's filtering.
        if value.bytes().any(|b| (b < 0x20 && b != 0x09) || b == 0x7f) {
            return Err(ProxyError::bad_request(
                "invalid control character in header value",
            ));
        }
        headers.push((name.trim().to_string(), value.to_string()));
    }
    if headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
    }) {
        return Err(ProxyError::new(
            501,
            "Not Implemented",
            "chunked request bodies are not supported by the egress broker",
        ));
    }
    let content_length = match headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
    {
        Some((_, value)) => value
            .trim()
            .parse::<usize>()
            .map_err(|_| ProxyError::bad_request("invalid Content-Length"))?,
        None => 0,
    };
    if content_length > max_body {
        return Err(ProxyError::new(
            413,
            "Payload Too Large",
            format!("request body exceeds limit of {max_body} bytes"),
        ));
    }
    let mut body = buffer[header_end + 4..].to_vec();
    while body.len() < content_length {
        let remaining = content_length - body.len();
        let mut part = vec![0u8; remaining.min(8192)];
        let read = stream
            .read(&mut part)
            .map_err(|e| ProxyError::bad_request(format!("read request body: {e}")))?;
        if read == 0 {
            return Err(ProxyError::bad_request("truncated request body"));
        }
        body.extend_from_slice(&part[..read]);
    }
    body.truncate(content_length);
    Ok(ParsedRequest {
        method,
        target,
        headers,
        body,
    })
}
