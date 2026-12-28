//! Every-phrase schedule parsing (`every monday 9am`, `every 5 minutes`,
//! `every weekday at 09:30`) and time-of-day parsing.

use crate::expr::parse_cron;
use crate::schedule::ParsedSchedule;
use crate::{CronError, CronResult};

pub(crate) fn parse_every_phrase(
    raw: &str,
    tz_pin: Option<&str>,
) -> CronResult<Option<ParsedSchedule>> {
    let lower = raw.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("every ") else {
        return Ok(None);
    };
    let rest = rest.trim();
    if rest == "minute" {
        return Ok(Some(ParsedSchedule::Cron {
            expr: parse_cron("* * * * *")?,
            raw: raw.to_string(),
            timezone: tz_pin.map(str::to_string),
            human_override: Some("every minute".into()),
        }));
    }
    if rest == "hour" {
        return Ok(Some(ParsedSchedule::Cron {
            expr: parse_cron("0 * * * *")?,
            raw: raw.to_string(),
            timezone: tz_pin.map(str::to_string),
            human_override: Some("every hour".into()),
        }));
    }
    // every N minutes/hours/days/weeks
    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.len() == 2
        && let Ok(n) = parts[0].parse::<i64>()
        && n > 0
    {
        let unit = parts[1].trim_end_matches('s');
        let ms = match unit {
            "minute" => 60_000,
            "hour" => 3_600_000,
            "day" => 86_400_000,
            "week" => 7 * 86_400_000,
            _ => 0,
        };
        if ms > 0 {
            return Ok(Some(ParsedSchedule::Duration {
                interval_ms: n.saturating_mul(ms),
                raw: raw.to_string(),
            }));
        }
    }
    // every day|weekday|<weekday> [at] [time]
    let (subject, time_part) = split_at_time(rest);
    let (hour, minute) = match time_part {
        Some(t) => parse_time_of_day(t)?,
        None => (0, 0),
    };
    let cron = match subject {
        "day" => format!("{minute} {hour} * * *"),
        "weekday" | "weekdays" => format!("{minute} {hour} * * 1-5"),
        other => {
            let dow = parse_weekday(other).ok_or_else(|| {
                CronError::InvalidSchedule(format!("unknown every-phrase schedule: {raw}"))
            })?;
            format!("{minute} {hour} * * {dow}")
        }
    };
    let human = match subject {
        "day" => format!("every day at {hour:02}:{minute:02}"),
        "weekday" | "weekdays" => format!("every weekday at {hour:02}:{minute:02}"),
        other => format!(
            "every {} at {hour:02}:{minute:02}",
            weekday_name(other).unwrap_or(other)
        ),
    };
    Ok(Some(ParsedSchedule::Cron {
        expr: parse_cron(&cron)?,
        raw: raw.to_string(),
        timezone: tz_pin.map(str::to_string),
        human_override: Some(human),
    }))
}

fn split_at_time(rest: &str) -> (&str, Option<&str>) {
    let rest = rest.trim();
    if let Some((left, right)) = rest.split_once(" at ") {
        return (left.trim(), Some(right.trim()));
    }
    // `every monday 9am` without "at": split the trailing time token.
    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.len() == 2 && parse_time_of_day(parts[1]).is_ok() {
        return (parts[0], Some(parts[1]));
    }
    (rest, None)
}

fn parse_weekday(raw: &str) -> Option<u8> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "sunday" | "sun" => Some(0),
        "monday" | "mon" => Some(1),
        "tuesday" | "tue" | "tues" => Some(2),
        "wednesday" | "wed" => Some(3),
        "thursday" | "thu" | "thur" | "thurs" => Some(4),
        "friday" | "fri" => Some(5),
        "saturday" | "sat" => Some(6),
        _ => None,
    }
}

fn weekday_name(raw: &str) -> Option<&'static str> {
    match parse_weekday(raw)? {
        0 => Some("Sunday"),
        1 => Some("Monday"),
        2 => Some("Tuesday"),
        3 => Some("Wednesday"),
        4 => Some("Thursday"),
        5 => Some("Friday"),
        _ => Some("Saturday"),
    }
}

fn parse_time_of_day(raw: &str) -> CronResult<(u8, u8)> {
    let s = raw.trim().to_ascii_lowercase();
    if s == "midnight" {
        return Ok((0, 0));
    }
    if s == "noon" {
        return Ok((12, 0));
    }
    let (body, ampm) = if let Some(b) = s.strip_suffix("am") {
        (b.trim(), Some(false))
    } else if let Some(b) = s.strip_suffix("pm") {
        (b.trim(), Some(true))
    } else {
        (s.as_str(), None)
    };
    let (h_s, m_s) = match body.split_once(':') {
        Some((h, m)) => (h, Some(m)),
        None => (body, None),
    };
    let mut hour: i64 = h_s
        .parse()
        .map_err(|_| CronError::InvalidSchedule(format!("invalid time '{raw}'")))?;
    let minute: i64 = match m_s {
        Some(m) => m
            .parse()
            .map_err(|_| CronError::InvalidSchedule(format!("invalid time '{raw}'")))?,
        None => 0,
    };
    if let Some(pm) = ampm {
        if !(1..=12).contains(&hour) {
            return Err(CronError::InvalidSchedule(format!("invalid time '{raw}'")));
        }
        if pm && hour != 12 {
            hour += 12;
        } else if !pm && hour == 12 {
            hour = 0;
        }
    }
    if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) {
        return Err(CronError::InvalidSchedule(format!("invalid time '{raw}'")));
    }
    Ok((hour as u8, minute as u8))
}
