//! Text decoding for `Read` (spec 0021a): UTF-8 plus UTF-16 LE/BE detection,
//! strict-then-lossy decoding, 10 MiB transcode cap, binary refusal.

/// UTF-16 files above this size are refused (convert to UTF-8 first).
pub const TRANSCODE_MAX_BYTES: usize = 10 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodingKind {
    Utf8,
    Utf16Le,
    Utf16Be,
}

impl EncodingKind {
    pub fn display(self) -> &'static str {
        match self {
            EncodingKind::Utf8 => "UTF-8",
            EncodingKind::Utf16Le => "UTF-16 LE",
            EncodingKind::Utf16Be => "UTF-16 BE",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedFile {
    pub text: String,
    /// `None` for UTF-8; display name for transcoded UTF-16.
    pub encoding: Option<&'static str>,
    pub lossy: bool,
}

/// Detect BOM-marked UTF-16 or NUL-pattern UTF-16 (without BOM).
pub fn detect_encoding(bytes: &[u8]) -> EncodingKind {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return EncodingKind::Utf16Le;
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return EncodingKind::Utf16Be;
    }
    if !bytes.len().is_multiple_of(2) {
        return EncodingKind::Utf8;
    }
    let len = bytes.len().min(4096) & !1;
    if len < 2 {
        return EncodingKind::Utf8;
    }
    let pairs = len / 2;
    let mut even_zeros = 0usize;
    let mut odd_zeros = 0usize;
    for i in (0..len).step_by(2) {
        if bytes[i] == 0 {
            even_zeros += 1;
        }
        if bytes[i + 1] == 0 {
            odd_zeros += 1;
        }
    }
    if odd_zeros * 10 >= pairs * 3 && even_zeros * 10 < pairs {
        EncodingKind::Utf16Le
    } else if even_zeros * 10 >= pairs * 3 && odd_zeros * 10 < pairs {
        EncodingKind::Utf16Be
    } else {
        EncodingKind::Utf8
    }
}

fn not_readable(path: &str) -> String {
    format!("\"{path}\" is not readable as UTF-8 text. Only text files can be read.")
}

fn not_utf8(path: &str) -> String {
    format!(
        "\"{path}\" is not valid UTF-8 or UTF-16 text. Only UTF-8 and UTF-16 text files can be \
         read; for other encodings (e.g. GBK), convert the file to UTF-8 first (e.g. with `iconv`)."
    )
}

/// Decode raw file bytes as UTF-8 or UTF-16 text.
pub fn decode(bytes: &[u8], path: &str) -> Result<DecodedFile, String> {
    match detect_encoding(bytes) {
        EncodingKind::Utf8 => {
            let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            let text = std::str::from_utf8(body).map_err(|_| not_utf8(path))?;
            if text.contains('\0') {
                return Err(not_readable(path));
            }
            Ok(DecodedFile {
                text: text.to_string(),
                encoding: None,
                lossy: false,
            })
        }
        kind => {
            let label = kind.display();
            if bytes.len() > TRANSCODE_MAX_BYTES {
                return Err(format!(
                    "\"{path}\" is {label} text but too large to transcode ({} bytes > \
                     {TRANSCODE_MAX_BYTES}). Convert it to UTF-8 first (e.g. with `iconv`).",
                    bytes.len()
                ));
            }
            let (body, le) = match kind {
                EncodingKind::Utf16Le => (bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes), true),
                EncodingKind::Utf16Be => {
                    (bytes.strip_prefix(&[0xFE, 0xFF]).unwrap_or(bytes), false)
                }
                EncodingKind::Utf8 => unreachable!(),
            };
            let mut lossy = !body.len().is_multiple_of(2);
            let (pairs, _) = body.as_chunks::<2>();
            let units = pairs.iter().map(|pair| {
                if le {
                    u16::from_le_bytes(*pair)
                } else {
                    u16::from_be_bytes(*pair)
                }
            });
            let mut text = String::new();
            for decoded in char::decode_utf16(units) {
                match decoded {
                    Ok(ch) => text.push(ch),
                    Err(_) => {
                        text.push('\u{FFFD}');
                        lossy = true;
                    }
                }
            }
            if text.contains('\0') {
                return Err(not_readable(path));
            }
            Ok(DecodedFile {
                text,
                encoding: Some(label),
                lossy,
            })
        }
    }
}

/// Decode strict UTF-8 for Edit (UTF-16 files must be converted first).
pub fn decode_utf8(path: &str, bytes: &[u8]) -> Result<String, String> {
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let text = std::str::from_utf8(body).map_err(|_| {
        format!("\"{path}\" is not UTF-8 text. Convert it to UTF-8 first (e.g. with `iconv`).")
    })?;
    if text.contains('\0') {
        return Err(not_readable(path));
    }
    Ok(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_and_utf16_with_bom_and_without() {
        let utf8 = decode(b"\xEF\xBB\xBFhello", "a").unwrap();
        assert_eq!(utf8.text, "hello");
        assert!(utf8.encoding.is_none() && !utf8.lossy);

        let mut le = vec![0xFF, 0xFE];
        for unit in "hi\n".encode_utf16() {
            le.extend_from_slice(&unit.to_le_bytes());
        }
        let decoded = decode(&le, "a").unwrap();
        assert_eq!(decoded.text, "hi\n");
        assert_eq!(decoded.encoding, Some("UTF-16 LE"));
        assert!(!decoded.lossy);

        let mut be = Vec::new();
        for unit in "ok".encode_utf16() {
            be.extend_from_slice(&unit.to_be_bytes());
        }
        let decoded = decode(&be, "a").unwrap();
        assert_eq!(decoded.text, "ok");
        assert_eq!(decoded.encoding, Some("UTF-16 BE"));
    }

    #[test]
    fn lossy_utf16_replaces_unpaired_surrogate_and_refuses_bad_inputs() {
        let bytes = [0xFF, 0xFE, 0x41, 0x00, 0x00, 0xD8, 0x42, 0x00];
        let decoded = decode(&bytes, "a").unwrap();
        assert!(decoded.lossy);
        assert!(decoded.text.contains('\u{FFFD}'));
        assert!(decode(&[0xFF, 0xFE, 0x41], "a").unwrap().lossy);
        assert!(decode(b"\x00\x01\x02", "a").is_err());
        let mut big = vec![0u8; TRANSCODE_MAX_BYTES + 2];
        big[0] = 0xFF;
        big[1] = 0xFE;
        assert!(decode(&big, "a").unwrap_err().contains("too large"));
    }
}
