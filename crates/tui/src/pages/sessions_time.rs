//! Session picker time/width helpers: RFC 3339 parsing, relative time
//! (`just now`, `5m ago`, `3h ago`, `2d ago`), `~` home aliasing and
//! width-clamped truncation.

use crate::markdown::display_width;

const ELLIPSIS: &str = "…";

/// Parse `YYYY-MM-DDTHH:MM:SSZ` (or with fractional seconds / offset) to unix ms.
pub fn rfc3339_to_ms(text: &str) -> i64 {
    let bytes = text.as_bytes();
    if bytes.len() < 20 {
        return 0;
    }
    let parse = |range: std::ops::Range<usize>| -> Option<i64> { text.get(range)?.parse().ok() };
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(s)) = (
        parse(0..4),
        parse(5..7),
        parse(8..10),
        parse(11..13),
        parse(14..16),
        parse(17..19),
    ) else {
        return 0;
    };
    let days = days_from_civil(y, mo, d);
    let secs = days * 86_400 + h * 3600 + mi * 60 + s;
    // Apply a trailing timezone offset when present (e.g. +02:00).
    let mut secs = secs;
    if bytes.len() >= 25
        && let Some(sign) = text.get(19..20)
        && let (Some(oh), Some(om)) = (parse(20..22), parse(23..25))
    {
        let offset = oh * 3600 + om * 60;
        // A `+` offset means local time is ahead of UTC.
        if sign == "+" {
            secs -= offset;
        } else if sign == "-" {
            secs += offset;
        }
    }
    secs * 1000
}

/// Howard Hinnant's `days_from_civil`.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Old `formatRelativeTime` using millisecond timestamps.
pub fn format_relative_time(updated_ms: i64, now_ms: i64) -> String {
    if updated_ms <= 0 {
        return String::new();
    }
    let diff_sec = ((now_ms - updated_ms).max(0)) / 1000;
    if diff_sec < 60 {
        return "just now".to_string();
    }
    let minutes = diff_sec / 60;
    if minutes < 60 {
        return format!("{minutes}m ago");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{hours}h ago");
    }
    format!("{}d ago", hours / 24)
}

/// Replace a leading home directory with `~` (old `homeAlias`).
pub fn home_alias(path: &str, home: &str) -> String {
    if !home.is_empty() && path.starts_with(home) {
        format!("~{}", &path[home.len()..])
    } else {
        path.to_string()
    }
}

/// Truncate to `width` display columns with a trailing ellipsis.
pub fn truncate_right(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if display_width(text) <= width {
        return text.to_string();
    }
    if width == 1 {
        return ELLIPSIS.to_string();
    }
    let budget = width - 1;
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let w = display_width(&ch.to_string());
        if used + w > budget {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push_str(ELLIPSIS);
    out
}
