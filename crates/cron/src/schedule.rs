//! Schedule parsing (cron, duration, every-phrase, ISO one-shot), human copy
//! dispatch and next-fire computation.

use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

use crate::expr::{CronExpr, next_after_in_tz, parse_cron, resolve_timezone};
use crate::human::{cron_human, format_local_iso, human_duration};
use crate::phrase::parse_every_phrase;
use crate::{CronError, CronResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedSchedule {
    Cron {
        expr: CronExpr,
        raw: String,
        timezone: Option<String>,
        human_override: Option<String>,
    },
    Duration {
        interval_ms: i64,
        raw: String,
    },
    OneShot {
        at_ms: i64,
        raw: String,
        timezone: Option<String>,
    },
}

/// Input accepted by [`parse_schedule`] (raw schedule + optional IANA pin).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleInput<'a> {
    pub raw: &'a str,
    pub timezone: Option<&'a str>,
}

impl ParsedSchedule {
    pub fn timezone(&self) -> Option<&str> {
        match self {
            ParsedSchedule::Cron { timezone, .. } | ParsedSchedule::OneShot { timezone, .. } => {
                timezone.as_deref()
            }
            ParsedSchedule::Duration { .. } => None,
        }
    }

    pub fn raw(&self) -> &str {
        match self {
            ParsedSchedule::Cron { raw, .. }
            | ParsedSchedule::Duration { raw, .. }
            | ParsedSchedule::OneShot { raw, .. } => raw,
        }
    }

    /// Next ideal (un-jittered) fire strictly after `from_ms`; duration schedules
    /// are anchored at `anchor_ms` (job creation time).
    pub fn next_ideal_after(&self, from_ms: i64, anchor_ms: i64) -> Option<i64> {
        match self {
            ParsedSchedule::Cron { expr, timezone, .. } => {
                let tz = resolve_timezone(timezone.as_deref()).ok()?;
                next_after_in_tz(expr, from_ms, &tz)
            }
            ParsedSchedule::Duration { interval_ms, .. } => {
                if *interval_ms <= 0 {
                    return None;
                }
                let first = anchor_ms.saturating_add(*interval_ms);
                if first > from_ms {
                    return Some(first);
                }
                let delta = from_ms.saturating_sub(anchor_ms);
                let k = delta.div_euclid(*interval_ms).saturating_add(1);
                anchor_ms
                    .checked_add(k.checked_mul(*interval_ms)?)
                    .filter(|t| *t > from_ms)
            }
            ParsedSchedule::OneShot { at_ms, .. } => (*at_ms > from_ms).then_some(*at_ms),
        }
    }

    /// Period used for jitter/catch-up windows (Cron: gap to the next ideal).
    pub fn period_ms_from(&self, ideal_ms: i64, anchor_ms: i64) -> Option<i64> {
        match self {
            ParsedSchedule::Duration { interval_ms, .. } => Some(*interval_ms),
            ParsedSchedule::Cron { .. } => {
                let next = self.next_ideal_after(ideal_ms, anchor_ms)?;
                Some(next.saturating_sub(ideal_ms).max(1))
            }
            ParsedSchedule::OneShot { .. } => None,
        }
    }

    pub fn human_schedule(&self, recurring: bool) -> String {
        match self {
            ParsedSchedule::Cron {
                expr,
                human_override,
                raw,
                ..
            } => human_override.clone().unwrap_or_else(|| {
                if expr.raw.is_empty() {
                    raw.clone()
                } else {
                    cron_human(expr)
                }
            }),
            ParsedSchedule::Duration { interval_ms, .. } => human_duration(*interval_ms),
            ParsedSchedule::OneShot {
                at_ms, timezone, ..
            } => {
                let tz =
                    resolve_timezone(timezone.as_deref()).unwrap_or_else(|_| TimeZone::system());
                let label = format_local_iso(*at_ms, &tz);
                if recurring {
                    label
                } else {
                    format!("once at {label}")
                }
            }
        }
    }
}

/// Parse any supported schedule form with an optional IANA timezone pin.
pub fn parse_schedule(raw: &str, timezone: Option<&str>) -> CronResult<ParsedSchedule> {
    let input = raw.trim();
    if input.is_empty() {
        return Err(CronError::InvalidSchedule(
            "schedule must not be empty".into(),
        ));
    }
    let tz_pin = timezone
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    if let Some(name) = tz_pin.as_deref() {
        resolve_timezone(Some(name))?;
    }
    let trimmed = input.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(interval_ms) = parse_duration(&trimmed) {
        return Ok(ParsedSchedule::Duration {
            interval_ms,
            raw: trimmed,
        });
    }
    if let Some(parsed) = parse_every_phrase(&trimmed, tz_pin.as_deref())? {
        return Ok(parsed);
    }
    if let Some(at_ms) = parse_iso_one_shot(&trimmed, tz_pin.as_deref())? {
        return Ok(ParsedSchedule::OneShot {
            at_ms,
            raw: trimmed,
            timezone: tz_pin,
        });
    }
    let expr = parse_cron(&trimmed)?;
    Ok(ParsedSchedule::Cron {
        expr,
        raw: trimmed,
        timezone: tz_pin,
        human_override: None,
    })
}

/// Parse `30m`, `2h`, `1d`, `90s`, `1h30m`, `2 weeks` (case-insensitive units).
pub fn parse_duration(raw: &str) -> Option<i64> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let bytes = lower.as_bytes();
    let mut i = 0usize;
    let mut total: i64 = 0;
    let mut any = false;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let num_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if num_start == i {
            return None;
        }
        let n: i64 = lower[num_start..i].parse().ok()?;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let unit_start = i;
        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        if unit_start == i {
            return None;
        }
        let unit_ms = match &lower[unit_start..i] {
            "s" | "sec" | "secs" | "second" | "seconds" => 1_000,
            "m" | "min" | "mins" | "minute" | "minutes" => 60_000,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3_600_000,
            "d" | "day" | "days" => 86_400_000,
            "w" | "week" | "weeks" => 7 * 86_400_000,
            _ => return None,
        };
        total = total.checked_add(n.checked_mul(unit_ms)?)?;
        any = true;
    }
    (any && total > 0).then_some(total)
}

fn parse_iso_one_shot(raw: &str, tz_pin: Option<&str>) -> CronResult<Option<i64>> {
    // Absolute RFC 3339 / timestamp (Z or numeric offset). Note: jiff's
    // Timestamp parser accepts a missing offset as UTC, so only take this path
    // when the string actually carries an explicit offset.
    if has_explicit_offset(raw)
        && let Ok(ts) = raw.parse::<Timestamp>()
    {
        return Ok(Some(ts.as_millisecond()));
    }
    // Date-only ISO (midnight in the pinned/local timezone). jiff's Date
    // parser tolerates a trailing time component, so require the exact
    // date-only shape (`YYYY-MM-DD`) before taking this path.
    if raw.len() == 10
        && let Ok(date) = raw.parse::<Date>()
    {
        let tz = resolve_timezone(tz_pin)?;
        let dt = DateTime::new(date.year(), date.month(), date.day(), 0, 0, 0, 0)
            .map_err(|e| CronError::InvalidSchedule(e.to_string()))?;
        let zoned = dt
            .to_zoned(tz)
            .map_err(|e| CronError::InvalidSchedule(e.to_string()))?;
        return Ok(Some(zoned.timestamp().as_millisecond()));
    }
    // Naive ISO datetime interpreted in the pinned/local timezone.
    if let Ok(dt) = raw.parse::<DateTime>() {
        let tz = resolve_timezone(tz_pin)?;
        let zoned = dt
            .to_zoned(tz)
            .map_err(|e| CronError::InvalidSchedule(e.to_string()))?;
        return Ok(Some(zoned.timestamp().as_millisecond()));
    }
    Ok(None)
}

/// True when an ISO datetime string ends with `Z` or a numeric UTC offset.
fn has_explicit_offset(raw: &str) -> bool {
    let Some((_, time)) = raw.split_once('T').or_else(|| raw.split_once('t')) else {
        return false;
    };
    if time.ends_with('Z') || time.ends_with('z') {
        return true;
    }
    time.find(['Z', 'z', '+', '-'])
        .map(|idx| &time[idx..])
        .is_some_and(|tail| tail.starts_with('+') || tail.starts_with('-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_and_phrases_parse() {
        assert_eq!(parse_duration("30m"), Some(1_800_000));
        assert_eq!(parse_duration("1h30m"), Some(5_400_000));
        assert_eq!(parse_duration("2d"), Some(172_800_000));
        assert_eq!(parse_duration("bogus"), None);
        let dur = parse_schedule("30m", None).unwrap();
        assert_eq!(dur.human_schedule(true), "every 30 minutes");
        let phrase = parse_schedule("every monday 9am", Some("UTC")).unwrap();
        assert_eq!(phrase.human_schedule(true), "every Monday at 09:00");
        assert_eq!(
            parse_schedule("every 5 minutes", None)
                .unwrap()
                .human_schedule(true),
            "every 5 minutes"
        );
        let iso = parse_schedule("2026-01-02T03:04:05Z", None).unwrap();
        assert!(matches!(iso, ParsedSchedule::OneShot { .. }));
    }
}
