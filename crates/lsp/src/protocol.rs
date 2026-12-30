//! LSP Content-Length framing, JSON-RPC message helpers and file-URI conversion.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::LspError;

/// Hard cap for one inbound/outbound LSP message (64 MiB).
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

/// Serialize `value` and prepend the LSP `Content-Length` header.
pub fn encode_message(value: &Value) -> Result<Vec<u8>, LspError> {
    let body = serde_json::to_vec(value)
        .map_err(|error| LspError::Protocol(format!("encode JSON-RPC: {error}")))?;
    if body.len() > MAX_MESSAGE_BYTES {
        return Err(LspError::Protocol(format!(
            "message too large ({} bytes, limit {MAX_MESSAGE_BYTES})",
            body.len()
        )));
    }
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut out = Vec::with_capacity(header.len() + body.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// Write one LSP-framed message.
pub fn write_message(writer: &mut impl Write, value: &Value) -> Result<(), LspError> {
    let bytes = encode_message(value)?;
    writer
        .write_all(&bytes)
        .and_then(|()| writer.flush())
        .map_err(|error| LspError::Io(error.to_string()))
}

/// Read one LSP-framed message; `Ok(None)` on clean EOF before a message starts.
pub fn read_message(reader: &mut impl BufRead) -> Result<Option<Value>, LspError> {
    let mut content_length: Option<usize> = None;
    let mut saw_header = false;
    loop {
        let mut line = String::new();
        let n = reader
            .read_line(&mut line)
            .map_err(|error| LspError::Io(error.to_string()))?;
        if n == 0 {
            if !saw_header {
                return Ok(None);
            }
            return Err(LspError::Protocol(
                "unexpected EOF while reading LSP headers".into(),
            ));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        saw_header = true;
        if let Some((name, value)) = trimmed.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            let parsed = value.trim().parse::<usize>().map_err(|_| {
                LspError::Protocol(format!("invalid Content-Length: {}", value.trim()))
            })?;
            if parsed > MAX_MESSAGE_BYTES {
                return Err(LspError::Protocol(format!(
                    "message too large ({parsed} bytes, limit {MAX_MESSAGE_BYTES})"
                )));
            }
            content_length = Some(parsed);
        }
    }
    let length =
        content_length.ok_or_else(|| LspError::Protocol("missing Content-Length header".into()))?;
    let mut body = vec![0u8; length];
    reader
        .read_exact(&mut body)
        .map_err(|error| LspError::Io(format!("read LSP body: {error}")))?;
    let value = serde_json::from_slice(&body)
        .map_err(|error| LspError::Protocol(format!("decode JSON-RPC: {error}")))?;
    Ok(Some(value))
}

/// Convert an absolute (or cwd-relative) path to a `file://` URI.
pub fn file_uri(path: &Path) -> String {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    let text = absolute.to_string_lossy().replace('\\', "/");
    let encoded = percent_encode(text.as_bytes());
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

/// Convert a `file://` URI back to a path; returns `None` for non-file URIs.
pub fn path_from_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let decoded = percent_decode(rest.as_bytes())?;
    let text = String::from_utf8(decoded).ok()?;
    #[cfg(windows)]
    {
        if let Some(stripped) = text.strip_prefix('/')
            && stripped.as_bytes().get(1) == Some(&b':')
        {
            return Some(PathBuf::from(stripped));
        }
    }
    Some(PathBuf::from(text))
}

fn percent_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        let ch = byte as char;
        let keep = ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_' | '~' | '/' | ':');
        if keep {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn percent_decode(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = hex_value(*bytes.get(index + 1)?)?;
            let low = hex_value(*bytes.get(index + 2)?)?;
            out.push((high << 4) | low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    Some(out)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn framing_roundtrip_and_bad_headers() {
        let message = json!({"jsonrpc": "2.0", "id": 7, "result": {"ok": true}});
        let mut bytes = Vec::new();
        write_message(&mut bytes, &message).unwrap();
        let mut reader = std::io::Cursor::new(bytes);
        let decoded = read_message(&mut reader).unwrap().unwrap();
        assert_eq!(decoded, message);
        assert!(read_message(&mut reader).unwrap().is_none());

        let mut bad = std::io::Cursor::new(b"Content-Length: 5\r\n\r\nnope!".to_vec());
        assert!(matches!(read_message(&mut bad), Err(LspError::Protocol(_))));
        let mut missing = std::io::Cursor::new(b"X: 1\r\n\r\n{}".to_vec());
        assert!(matches!(
            read_message(&mut missing),
            Err(LspError::Protocol(_))
        ));
    }

    #[test]
    fn file_uri_roundtrip_encodes_spaces_and_unicode() {
        let path = PathBuf::from("/tmp/omni code/tést.rs");
        let uri = file_uri(&path);
        assert!(
            uri.starts_with("file:///tmp/omni%20code/t%C3%A9st.rs"),
            "{uri}"
        );
        assert_eq!(path_from_uri(&uri).unwrap(), path);
        assert!(path_from_uri("https://example.com/a").is_none());
        assert!(path_from_uri("file:///bad%zz").is_none());
    }
}
