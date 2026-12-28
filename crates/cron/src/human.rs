//! Human-readable schedule copy (old `cronToHuman` patterns, duration and
//! ISO one-shot labels).

use std::collections::BTreeSet;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::expr::CronExpr;

/// Timeline cron copy: old `cronToHuman` patterns, fallback raw expression.
pub fn cron_human(expr: &CronExpr) -> String {
    let all_min = expr.minutes.len() == 60;
    let all_hour = expr.hours.len() == 24;
    let all_dom = expr.dom_wildcard;
    let all_month = expr.months.len() == 12;
    let all_dow = expr.dow_wildcard;
    if all_hour && all_dom && all_month && all_dow {
        if let Some(step) = detect_step(&expr.minutes, 0, 59)
            && step > 1
        {
            return format!("every {step} minutes");
        }
        if all_min {
            return "every minute".into();
        }
        if expr.minutes.len() == 1 {
            let m = *expr.minutes.iter().next().unwrap_or(&0);
            return format!("at minute {m} of every hour");
        }
    }
    if expr.minutes.len() == 1 && all_dom && all_month && all_dow {
        let m = *expr.minutes.iter().next().unwrap_or(&0);
        if let Some(step) = detect_step(&expr.hours, 0, 23)
            && step > 1
        {
            return format!("every {step} hours at minute {m:02}");
        }
    }
    if expr.minutes.len() == 1 && expr.hours.len() == 1 && all_dom && all_month {
        let m = *expr.minutes.iter().next().unwrap_or(&0);
        let h = *expr.hours.iter().next().unwrap_or(&0);
        if all_dow {
            return format!("at {h:02}:{m:02} every day");
        }
        if let Some(dows) = format_dows(&expr.days_of_week) {
            return format!("at {h:02}:{m:02} on {dows}");
        }
    }
    if expr.minutes.len() == 1
        && expr.hours.len() == 1
        && expr.days_of_month.len() == 1
        && !expr.dom_wildcard
        && expr.months.len() == 1
        && all_dow
    {
        let m = *expr.minutes.iter().next().unwrap_or(&0);
        let h = *expr.hours.iter().next().unwrap_or(&0);
        let d = *expr.days_of_month.iter().next().unwrap_or(&1);
        let mo = *expr.months.iter().next().unwrap_or(&1);
        let month = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ]
        .get((mo as usize).saturating_sub(1))
        .copied()
        .unwrap_or("January");
        return format!("at {h:02}:{m:02} on day {d} of {month}");
    }
    expr.raw.clone()
}

fn detect_step(set: &BTreeSet<u8>, min: u8, max: u8) -> Option<u8> {
    let values: Vec<u8> = set.iter().copied().collect();
    if values.len() < 2 || values[0] != min {
        return None;
    }
    let step = values[1].checked_sub(values[0])?;
    if step == 0 {
        return None;
    }
    let mut expected = min as u16;
    for v in &values {
        if *v as u16 != expected {
            return None;
        }
        expected += step as u16;
    }
    if expected.saturating_sub(step as u16) > max as u16 {
        return None;
    }
    Some(step)
}

fn format_dows(set: &BTreeSet<u8>) -> Option<String> {
    let values: Vec<u8> = set.iter().copied().collect();
    if values.is_empty() {
        return None;
    }
    if values == [1, 2, 3, 4, 5] {
        return Some("weekdays".into());
    }
    if values == [0, 6] {
        return Some("weekends".into());
    }
    let names = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    Some(
        values
            .iter()
            .map(|v| names.get(*v as usize).copied().unwrap_or("Sunday"))
            .collect::<Vec<_>>()
            .join(", "),
    )
}

pub(crate) fn human_duration(interval_ms: i64) -> String {
    if interval_ms % 86_400_000 == 0 {
        format!("every {} days", interval_ms / 86_400_000)
    } else if interval_ms % 3_600_000 == 0 {
        let n = interval_ms / 3_600_000;
        format!("every {n} {}", if n == 1 { "hour" } else { "hours" })
    } else if interval_ms % 60_000 == 0 {
        let n = interval_ms / 60_000;
        format!("every {n} {}", if n == 1 { "minute" } else { "minutes" })
    } else {
        let n = interval_ms / 1_000;
        format!("every {n} {}", if n == 1 { "second" } else { "seconds" })
    }
}

pub(crate) fn format_local_iso(ms: i64, tz: &TimeZone) -> String {
    let z = Timestamp::from_millisecond(ms)
        .map(|t| t.to_zoned(tz.clone()))
        .ok();
    match z {
        Some(z) => {
            let offset = z.offset().seconds();
            let sign = if offset >= 0 { '+' } else { '-' };
            let abs = offset.unsigned_abs();
            let oh = abs / 3600;
            let om = (abs % 3600) / 60;
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{sign}{oh:02}:{om:02}",
                z.year(),
                z.month(),
                z.day(),
                z.hour(),
                z.minute(),
                z.second()
            )
        }
        None => format!("{ms}"),
    }
}

/// Format an epoch-ms instant as local ISO with numeric offset in an optional
/// IANA timezone pin (system local when absent). Used by host tools/TUI.
pub fn format_schedule_time(ms: i64, timezone: Option<&str>) -> String {
    let tz = crate::expr::resolve_timezone(timezone).unwrap_or_else(|_| TimeZone::system());
    format_local_iso(ms, &tz)
}
