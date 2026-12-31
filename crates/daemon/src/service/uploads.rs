//! Session uploads (spec 0025e R44): a bounded, session-scoped store for
//! files the browser sends (base64) — written atomically with 0600 under
//! `<home>/uploads/<session>/`, listed and served back by id.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::error::{ApiError, ApiErrorCode};

/// Decoded payload cap (8 MiB).
pub const MAX_UPLOAD_BYTES: usize = 8 * 1024 * 1024;
/// Files kept per session.
pub const MAX_UPLOADS_PER_SESSION: usize = 200;

/// Safe session directory: the id never contains separators (session ids are
/// `s-…`, but the check keeps `<home>/uploads` traversal-proof).
fn session_dir(home: &Path, session_id: &str) -> Option<PathBuf> {
    let ok = !session_id.is_empty()
        && session_id.len() <= 128
        && session_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        && !session_id.contains("..");
    ok.then(|| home.join("uploads").join(session_id))
}

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ApiErrorCode::InvalidRequest, message)
}

/// Keep a basename only: no separators, no traversal, bounded length.
pub fn safe_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    if name.is_empty() || name.len() > 128 {
        return Err(invalid("upload name must be 1–128 characters"));
    }
    if name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return Err(invalid("upload name must be a plain file name"));
    }
    Ok(name.to_string())
}

fn meta_path(dir: &Path) -> PathBuf {
    dir.join("upload.json")
}

fn read_meta(dir: &Path) -> Vec<Value> {
    std::fs::read_to_string(meta_path(dir))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), ApiError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| ApiError::new(ApiErrorCode::Internal, error.to_string()))?;
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let write = || -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.create(true).truncate(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        std::io::Write::write_all(&mut file, bytes)?;
        file.sync_all()
    };
    write().map_err(|error| ApiError::new(ApiErrorCode::Internal, error.to_string()))?;
    std::fs::rename(&tmp, path)
        .map_err(|error| ApiError::new(ApiErrorCode::Internal, error.to_string()))
}

fn write_meta(dir: &Path, entries: &[Value]) -> Result<(), ApiError> {
    let text = serde_json::to_string_pretty(&Value::Array(entries.to_vec()))
        .map_err(|error| ApiError::new(ApiErrorCode::Internal, error.to_string()))?;
    write_atomic(&meta_path(dir), text.as_bytes())
}

/// Decode standard base64 (padding required, as produced by browsers).
pub fn decode_base64(raw: &str) -> Result<Vec<u8>, ApiError> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut lookup = [255u8; 256];
    for (index, byte) in TABLE.iter().enumerate() {
        lookup[*byte as usize] = index as u8;
    }
    let bytes: Vec<u8> = raw
        .bytes()
        .filter(|byte| !matches!(byte, b'\n' | b'\r' | b' ' | b'\t'))
        .collect();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return Err(invalid("data_base64 must be padded base64"));
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().rev().take_while(|byte| **byte == b'=').count();
        if pad > 2 {
            return Err(invalid("data_base64 has too much padding"));
        }
        let mut values = [0u8; 4];
        for (index, byte) in chunk.iter().enumerate() {
            if *byte == b'=' {
                values[index] = 0;
                continue;
            }
            let value = lookup[*byte as usize];
            if value == 255 {
                return Err(invalid("data_base64 contains a non-base64 character"));
            }
            values[index] = value;
        }
        let triple = ((values[0] as u32) << 18)
            | ((values[1] as u32) << 12)
            | ((values[2] as u32) << 6)
            | (values[3] as u32);
        out.push((triple >> 16) as u8);
        if pad < 2 {
            out.push((triple >> 8) as u8);
        }
        if pad < 1 {
            out.push(triple as u8);
        }
    }
    Ok(out)
}

/// Store one upload; returns its metadata entry.
pub fn add(
    home: &Path,
    session_id: &str,
    name: &str,
    data_base64: &str,
) -> Result<Value, ApiError> {
    let name = safe_name(name)?;
    let bytes = decode_base64(data_base64)?;
    if bytes.is_empty() {
        return Err(invalid("upload is empty"));
    }
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(invalid(format!(
            "upload is larger than {MAX_UPLOAD_BYTES} bytes"
        )));
    }
    let dir = session_dir(home, session_id)
        .ok_or_else(|| invalid("session id is not a safe directory name"))?;
    std::fs::create_dir_all(&dir)
        .map_err(|error| ApiError::new(ApiErrorCode::Internal, error.to_string()))?;
    let mut entries = read_meta(&dir);
    if entries.len() >= MAX_UPLOADS_PER_SESSION {
        return Err(ApiError::new(
            ApiErrorCode::Conflict,
            format!("session already holds {MAX_UPLOADS_PER_SESSION} uploads"),
        ));
    }
    // A content-addressed id keeps identical uploads idempotent.
    let id = format!("{:016x}", content_id(&bytes, &name));
    let file = dir.join(&id);
    if !file.exists() {
        write_atomic(&file, &bytes)?;
    }
    let entry = json!({ "id": id, "name": name, "bytes": bytes.len() });
    if !entries
        .iter()
        .any(|entry| entry.get("id").and_then(Value::as_str) == Some(id.as_str()))
    {
        entries.push(entry.clone());
        write_meta(&dir, &entries)?;
    }
    Ok(entry)
}

/// Stored uploads of one session.
pub fn list(home: &Path, session_id: &str) -> Vec<Value> {
    session_dir(home, session_id)
        .map(|dir| read_meta(&dir))
        .unwrap_or_default()
}

/// Bytes and name of one upload, `None` when the id is unknown.
pub fn read(home: &Path, session_id: &str, id: &str) -> Option<(String, Vec<u8>)> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let entry = list(home, session_id)
        .into_iter()
        .find(|entry| entry.get("id").and_then(Value::as_str) == Some(id))?;
    let name = entry
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(id)
        .to_string();
    let bytes = std::fs::read(session_dir(home, session_id)?.join(id)).ok()?;
    Some((name, bytes))
}

/// A small deterministic content id (two mixed FNV-style passes over bytes
/// and name); not a cryptographic hash, only an idempotency key.
fn content_id(bytes: &[u8], name: &str) -> u64 {
    let mut a: u64 = 0xcbf2_9ce4_8422_2325;
    let mut b: u64 = 0x9e37_79b9_7f4a_7c15;
    for byte in bytes.iter().chain(name.as_bytes()) {
        a ^= u64::from(*byte);
        a = a.wrapping_mul(0x0000_0100_0000_01b3);
        b = b.rotate_left(5) ^ u64::from(*byte);
        b = b.wrapping_mul(0xff51_afd7_ed55_8ccd);
    }
    a ^ b.rotate_left(17)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_decodes_padded_input_and_rejects_garbage() {
        assert_eq!(decode_base64("aGk=").unwrap(), b"hi");
        assert_eq!(decode_base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(
            decode_base64("aGk").unwrap_err().code,
            ApiErrorCode::InvalidRequest
        );
        assert_eq!(
            decode_base64("a$k=").unwrap_err().code,
            ApiErrorCode::InvalidRequest
        );
    }

    #[test]
    fn names_are_basenames_only() {
        assert_eq!(safe_name(" shot.png ").unwrap(), "shot.png");
        for bad in ["", "..", "a/b.png", "a\\b.png", "./x"] {
            assert!(safe_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn uploads_round_trip_per_session_and_ids_are_stable() {
        let home = tempfile::tempdir().expect("tempdir");
        let first = add(home.path(), "s-1", "a.txt", "aGk=").expect("add");
        let id = first["id"].as_str().expect("id").to_string();
        assert_eq!(first["bytes"], 2);
        let again = add(home.path(), "s-1", "a.txt", "aGk=").expect("again");
        assert_eq!(again["id"], id.as_str());
        assert_eq!(list(home.path(), "s-1").len(), 1);
        assert!(list(home.path(), "s-2").is_empty());
        let (name, bytes) = read(home.path(), "s-1", &id).expect("read");
        assert_eq!(
            (name.as_str(), bytes.as_slice()),
            ("a.txt", b"hi".as_slice())
        );
        assert!(read(home.path(), "s-1", "../upload.json").is_none());
        assert!(read(home.path(), "../..", &id).is_none());
        assert!(read(home.path(), "s-1/../s-2", &id).is_none());
        assert!(add(home.path(), "s-1", "b.txt", "").is_err());
    }
}
