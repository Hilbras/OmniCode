//! 5-field cron parser and local-timezone next-fire computation (jiff tzdb,
//! DST-safe civil-minute iteration). Human copy lives in `human.rs`.

use std::collections::BTreeSet;

use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

use crate::{CronError, CronResult};

pub use crate::human::cron_human;

/// Parsed standard 5-field cron expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronExpr {
    pub raw: String,
    pub minutes: BTreeSet<u8>,
    pub hours: BTreeSet<u8>,
    pub days_of_month: BTreeSet<u8>,
    pub months: BTreeSet<u8>,
    pub days_of_week: BTreeSet<u8>,
    pub dom_wildcard: bool,
    pub dow_wildcard: bool,
}

impl CronExpr {
    pub fn matches_day(&self, day_of_month: u8, day_of_week: u8) -> bool {
        let dom_ok = self.days_of_month.contains(&day_of_month);
        let dow_ok = self.days_of_week.contains(&day_of_week);
        match (self.dom_wildcard, self.dow_wildcard) {
            (true, true) => true,
            (true, false) => dow_ok,
            (false, true) => dom_ok,
            (false, false) => dom_ok || dow_ok,
        }
    }
}

/// Resolve an optional IANA timezone pin; `None` uses the system local zone.
pub fn resolve_timezone(pin: Option<&str>) -> CronResult<TimeZone> {
    match pin.map(str::trim).filter(|p| !p.is_empty()) {
        Some(name) => TimeZone::get(name).map_err(|_| CronError::InvalidTimezone(name.to_string())),
        None => Ok(TimeZone::system()),
    }
}

/// Parse a 5-field cron expression (`M H DoM Mon DoW`).
pub fn parse_cron(expression: &str) -> CronResult<CronExpr> {
    let trimmed = expression.trim();
    if trimmed.is_empty() {
        return Err(CronError::InvalidCron("cron expression is empty".into()));
    }
    let fields: Vec<&str> = trimmed.split_whitespace().collect();
    if fields.len() != 5 {
        return Err(CronError::InvalidCron(format!(
            "cron expression must have exactly 5 fields (minute hour day-of-month month day-of-week); got {}",
            fields.len()
        )));
    }
    let minutes = parse_field(fields[0], 0, 59, "minute", None)?;
    let hours = parse_field(fields[1], 0, 23, "hour", None)?;
    let days_of_month = parse_field(fields[2], 1, 31, "day-of-month", None)?;
    let months = parse_field(fields[3], 1, 12, "month", Some(&MONTH_NAMES))?;
    let dow_raw = parse_field(fields[4], 0, 7, "day-of-week", Some(&DOW_NAMES))?;
    let days_of_week = dow_raw
        .into_iter()
        .map(|v| if v == 7 { 0 } else { v })
        .collect();
    Ok(CronExpr {
        raw: fields.join(" "),
        minutes,
        hours,
        days_of_month,
        months,
        days_of_week,
        dom_wildcard: fields[2] == "*",
        dow_wildcard: fields[4] == "*",
    })
}

const MONTH_NAMES: [&str; 12] = [
    "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
];
const DOW_NAMES: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];

fn parse_field(
    field: &str,
    min: u8,
    max: u8,
    name: &str,
    names: Option<&[&str]>,
) -> CronResult<BTreeSet<u8>> {
    if field.is_empty() {
        return Err(CronError::InvalidCron(format!(
            "cron {name} field is empty"
        )));
    }
    let mut out = BTreeSet::new();
    for term in field.split(',') {
        if term.is_empty() {
            return Err(CronError::InvalidCron(format!(
                "cron {name} field has empty term in list"
            )));
        }
        add_term(&mut out, term, min, max, name, names)?;
    }
    if out.is_empty() {
        return Err(CronError::InvalidCron(format!(
            "cron {name} field matches no values"
        )));
    }
    Ok(out)
}

fn add_term(
    out: &mut BTreeSet<u8>,
    term: &str,
    min: u8,
    max: u8,
    name: &str,
    names: Option<&[&str]>,
) -> CronResult<()> {
    let (range_part, step) = match term.split_once('/') {
        Some((range, step_str)) => {
            if step_str.is_empty() {
                return Err(CronError::InvalidCron(format!(
                    "cron {name} step is empty in \"{term}\""
                )));
            }
            let step = parse_uint(step_str, name, "step")?;
            if step == 0 {
                return Err(CronError::InvalidCron(format!(
                    "cron {name} step must be a positive integer (got \"{step_str}\")"
                )));
            }
            if range.is_empty() {
                return Err(CronError::InvalidCron(format!(
                    "cron {name} step needs a range or \"*\" before \"/\" in \"{term}\""
                )));
            }
            (range, step)
        }
        None => (term, 1),
    };
    let (lo, hi) = if range_part == "*" {
        (min, max)
    } else if let Some((lo_s, hi_s)) = range_part.split_once('-') {
        let lo = parse_value(lo_s, name, names)?;
        let hi = parse_value(hi_s, name, names)?;
        if lo < min || hi > max || lo > hi {
            return Err(CronError::InvalidCron(format!(
                "cron {name} range {lo}-{hi} out of bounds (must be {min}..{max}, ascending)"
            )));
        }
        (lo, hi)
    } else {
        let single = parse_value(range_part, name, names)?;
        if single < min || single > max {
            return Err(CronError::InvalidCron(format!(
                "cron {name} value {single} out of range {min}..{max}"
            )));
        }
        if term.contains('/') {
            (single, max)
        } else {
            out.insert(single);
            return Ok(());
        }
    };
    let mut v = lo as u32;
    while v <= hi as u32 {
        out.insert(v as u8);
        v += step as u32;
    }
    Ok(())
}

fn parse_uint(raw: &str, name: &str, role: &str) -> CronResult<u8> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(CronError::InvalidCron(format!(
            "cron {name} {role} must be a non-negative integer with digits only (got \"{raw}\")"
        )));
    }
    raw.parse::<u8>().map_err(|_| {
        CronError::InvalidCron(format!(
            "cron {name} {role} must be a non-negative integer with digits only (got \"{raw}\")"
        ))
    })
}

fn parse_value(raw: &str, name: &str, names: Option<&[&str]>) -> CronResult<u8> {
    if let Some(names) = names {
        let upper = raw.to_ascii_uppercase();
        if let Some(idx) = names.iter().position(|n| *n == upper) {
            let base = if name == "month" { 1 } else { 0 };
            return Ok((idx as u8) + base);
        }
        if let Some(idx) = names
            .iter()
            .position(|n| upper.len() >= 3 && n.starts_with(&upper))
        {
            let base = if name == "month" { 1 } else { 0 };
            return Ok((idx as u8) + base);
        }
    }
    parse_uint(raw, name, "value")
}

/// Next matching local minute strictly after `from_ms`, in `tz` (None when no
/// match exists within ~5 years). DST gaps use jiff's compatible resolution
/// (shift forward); ambiguous folds pick the earlier offset.
pub fn next_after_in_tz(expr: &CronExpr, from_ms: i64, tz: &TimeZone) -> Option<i64> {
    let start_ms = from_ms
        .div_euclid(60_000)
        .checked_mul(60_000)?
        .checked_add(60_000)?;
    let start = Timestamp::from_millisecond(start_ms)
        .ok()?
        .to_zoned(tz.clone());
    let mut date = start.date();
    let start_year = date.year();
    let mut hour = start.hour() as u8;
    let mut minute = start.minute() as u8;
    let deadline_year = start_year.saturating_add(5);
    for _ in 0..500_000 {
        if date.year() > deadline_year {
            return None;
        }
        let month = date.month() as u8;
        if !expr.months.contains(&month) {
            let (ny, nm) = if month == 12 {
                (date.year().saturating_add(1), 1u8)
            } else {
                (date.year(), month + 1)
            };
            date = Date::new(ny, nm as i8, 1).ok()?;
            hour = 0;
            minute = 0;
            continue;
        }
        let dom = date.day() as u8;
        let dow = ((date.weekday().to_monday_zero_offset() + 1) % 7) as u8;
        if !expr.matches_day(dom, dow) {
            date = date.tomorrow().ok()?;
            hour = 0;
            minute = 0;
            continue;
        }
        if !expr.hours.contains(&hour) {
            hour += 1;
            if hour > 23 {
                date = date.tomorrow().ok()?;
                hour = 0;
            }
            minute = 0;
            continue;
        }
        if !expr.minutes.contains(&minute) {
            minute += 1;
            if minute > 59 {
                minute = 0;
                hour += 1;
                if hour > 23 {
                    date = date.tomorrow().ok()?;
                    hour = 0;
                }
            }
            continue;
        }
        if let Ok(dt) = DateTime::new(
            date.year(),
            date.month(),
            date.day(),
            hour as i8,
            minute as i8,
            0,
            0,
        ) && let Ok(zoned) = dt.to_zoned(tz.clone())
        {
            let ts = zoned.timestamp().as_millisecond();
            if ts > from_ms {
                return Some(ts);
            }
        }
        // Candidate could not be represented or resolved behind `from_ms`
        // (DST fold); advance one minute.
        minute += 1;
        if minute > 59 {
            minute = 0;
            hour += 1;
            if hour > 23 {
                date = date.tomorrow().ok()?;
                hour = 0;
            }
        }
    }
    None
}
