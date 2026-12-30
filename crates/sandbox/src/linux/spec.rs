//! Binary encoding of a prepared Landlock ruleset for the helper binary.
//!
//! The parent expands and canonicalizes rules, then passes a hex-encoded
//! payload to `omnicode-sandbox-exec` running inside the bubblewrap sandbox;
//! the helper applies the ruleset and `exec`s the shell.

use std::ffi::CString;

use super::landlock_apply::{PreparedLandlock, PreparedPathRule};
use crate::types::SandboxError;

const MAGIC: &[u8; 5] = b"OCLL1";
const MAX_RULES: usize = 16_384;

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn read_u32(bytes: &[u8], at: &mut usize) -> Option<u32> {
    let slice = bytes.get(*at..*at + 4)?;
    *at += 4;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

fn read_u64(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let slice = bytes.get(*at..*at + 8)?;
    *at += 8;
    Some(u64::from_le_bytes(slice.try_into().ok()?))
}

/// Encode a prepared Landlock ruleset into a compact byte payload.
pub fn encode_prepared_landlock(plan: &PreparedLandlock) -> Result<Vec<u8>, SandboxError> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    put_u32(&mut out, plan.attr_size);
    put_u64(&mut out, plan.handled_access_fs);
    put_u64(&mut out, plan.handled_access_net);
    put_u32(&mut out, plan.rules.len() as u32);
    for rule in &plan.rules {
        let bytes = rule.path.as_bytes();
        let len = u32::try_from(bytes.len())
            .map_err(|_| SandboxError::InvalidRequest("landlock rule path too long".into()))?;
        put_u64(&mut out, rule.access);
        put_u32(&mut out, len);
        out.extend_from_slice(bytes);
    }
    Ok(out)
}

/// Decode a payload produced by [`encode_prepared_landlock`].
pub fn decode_prepared_landlock(bytes: &[u8]) -> Result<PreparedLandlock, SandboxError> {
    if !bytes.starts_with(MAGIC) {
        return Err(SandboxError::InvalidRequest(
            "invalid landlock spec magic".into(),
        ));
    }
    let mut at = MAGIC.len();
    let invalid = || SandboxError::InvalidRequest("truncated landlock spec".into());
    let attr_size = read_u32(bytes, &mut at).ok_or_else(invalid)?;
    let handled_access_fs = read_u64(bytes, &mut at).ok_or_else(invalid)?;
    let handled_access_net = read_u64(bytes, &mut at).ok_or_else(invalid)?;
    let count = read_u32(bytes, &mut at).ok_or_else(invalid)? as usize;
    if count > MAX_RULES {
        return Err(SandboxError::InvalidRequest(
            "too many landlock rules".into(),
        ));
    }
    let mut rules = Vec::with_capacity(count);
    for _ in 0..count {
        let access = read_u64(bytes, &mut at).ok_or_else(invalid)?;
        let len = read_u32(bytes, &mut at).ok_or_else(invalid)? as usize;
        let end = at.checked_add(len).ok_or_else(invalid)?;
        let path = bytes.get(at..end).ok_or_else(invalid)?.to_vec();
        at = end;
        let path = CString::new(path)
            .map_err(|_| SandboxError::InvalidRequest("landlock rule path contains NUL".into()))?;
        rules.push(PreparedPathRule { path, access });
    }
    if at != bytes.len() {
        return Err(SandboxError::InvalidRequest(
            "trailing landlock spec bytes".into(),
        ));
    }
    Ok(PreparedLandlock {
        attr_size,
        handled_access_fs,
        handled_access_net,
        rules,
    })
}

/// Lowercase hex encoding (no extra dependencies).
pub fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Decode lowercase/uppercase hex.
pub fn decode_hex(text: &str) -> Result<Vec<u8>, SandboxError> {
    fn nibble(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let raw = text.as_bytes();
    if !raw.len().is_multiple_of(2) {
        return Err(SandboxError::InvalidRequest("odd hex length".into()));
    }
    let mut out = Vec::with_capacity(raw.len() / 2);
    for pair in raw.chunks(2) {
        let hi =
            nibble(pair[0]).ok_or_else(|| SandboxError::InvalidRequest("invalid hex".into()))?;
        let lo =
            nibble(pair[1]).ok_or_else(|| SandboxError::InvalidRequest("invalid hex".into()))?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}
