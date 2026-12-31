//! Session metadata helpers: prompt sanitization, auto-title rule, atomic
//! session.json IO and time-ordered id fragments.

use std::fs;
use std::path::Path;

use omnicode_kernel::Result;
use omnicode_protocol::SessionMeta;

use crate::meta_sanitize::redact_tokens;

pub(crate) const MAX_TITLE_CHARS: usize = 200;
const MAX_LAST_PROMPT_CHARS: usize = 4000;

/// Old `isUntitled`: empty/whitespace, or the default creation title.
pub(crate) fn is_untitled(title: &str) -> bool {
    let trimmed = title.trim();
    trimmed.is_empty() || trimmed == "New Session" || trimmed == "New session"
}

/// Old `promptMetadataTextFromText`: redact obvious secrets, collapse control
/// characters and whitespace, trim, and cap at 4000 chars.
pub(crate) fn sanitize_prompt_metadata(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len().min(MAX_LAST_PROMPT_CHARS));
    let mut rest = text;
    // Redact PEM private key blocks.
    while let Some(start) = rest.find("-----BEGIN ") {
        let Some(end_rel) = rest[start..].find("-----END ") else {
            break;
        };
        let after_end = &rest[start + end_rel..];
        let Some(line_end) = after_end.find("-----") else {
            break;
        };
        let end = start + end_rel + line_end + 5;
        out.push_str(&rest[..start]);
        out.push_str("[redacted]");
        rest = &rest[end..];
    }
    out.push_str(rest);
    let mut collapsed = String::with_capacity(out.len());
    let mut last_space = false;
    for ch in out.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !last_space {
                collapsed.push(' ');
                last_space = true;
            }
        } else {
            collapsed.push(ch);
            last_space = false;
        }
    }
    let sanitized = redact_tokens(collapsed.trim());
    if sanitized.is_empty() {
        None
    } else {
        Some(sanitized.chars().take(MAX_LAST_PROMPT_CHARS).collect())
    }
}

pub(crate) fn write_meta(path: &Path, meta: &SessionMeta) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    {
        use std::io::Write as _;
        options
            .open(&tmp)?
            .write_all(&serde_json::to_vec_pretty(meta)?)?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

pub(crate) fn read_meta(path: &Path) -> Result<SessionMeta> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

/// Time-ordered id fragment: unix ms + process pid + counter-mixed suffix
/// (no uuid dep). The counter keeps rapid same-millisecond creates unique.
pub(crate) fn uuid_v7_like() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let rand: u64 = (ms.wrapping_mul(6364136223846793005)
        ^ pid.wrapping_mul(1442695040888963407)
        ^ seq.wrapping_mul(2862933555777941757))
        >> 16;
    format!("{:x}-{:x}-{:05x}", ms, pid, rand & 0xfffff)
}
