//! Deterministic jitter, coalesced missed-slot counting, stale check and
//! catch-up/grace window math.

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::expr::resolve_timezone;
use crate::limits::{
    ONE_SHOT_GRACE_MS, ONE_SHOT_JITTER_MAX_MS, RECURRING_JITTER_CAP_MS, RECURRING_JITTER_FRACTION,
    STALE_AFTER_MS, catch_up_window_ms,
};
use crate::schedule::ParsedSchedule;

/// Deterministic jitter fraction in `[0, 1)` from an 8-hex id (or djb2 hash).
pub fn fraction_from_id(id: &str) -> f64 {
    let trimmed = id.trim();
    if trimmed.len() == 8 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        let n = u32::from_str_radix(trimmed, 16).unwrap_or(0);
        return n as f64 / 0x1_0000_0000u64 as f64;
    }
    let mut hash: u32 = 5381;
    for ch in id.chars() {
        hash = hash
            .wrapping_shl(5)
            .wrapping_add(hash)
            .wrapping_add(ch as u32);
    }
    hash as f64 / 0x1_0000_0000u64 as f64
}

/// Recurring jitter offset in `[0, min(10% period, 15 min))`.
pub fn recurring_jitter_offset(id: &str, period_ms: i64) -> i64 {
    let cap = ((period_ms.max(0) as f64) * RECURRING_JITTER_FRACTION) as i64;
    let cap = cap.clamp(0, RECURRING_JITTER_CAP_MS);
    if cap == 0 {
        0
    } else {
        (cap as f64 * fraction_from_id(id)) as i64
    }
}

/// One-shot jitter offset: up to 90 s forward for round :00/:30 local minutes.
pub fn one_shot_jitter_offset(id: &str, ideal_ms: i64, tz: &TimeZone) -> i64 {
    if ideal_ms.rem_euclid(60_000) != 0 {
        return 0;
    }
    let minute = Timestamp::from_millisecond(ideal_ms)
        .map(|t| t.to_zoned(tz.clone()).minute())
        .unwrap_or(-1);
    if minute != 0 && minute != 30 {
        return 0;
    }
    (ONE_SHOT_JITTER_MAX_MS as f64 * fraction_from_id(id)) as i64
}

/// Apply deterministic jitter to one ideal fire.
pub fn apply_jitter(
    id: &str,
    schedule: &ParsedSchedule,
    ideal_ms: i64,
    anchor_ms: i64,
    recurring: bool,
    no_jitter: bool,
) -> i64 {
    if no_jitter {
        return ideal_ms;
    }
    if recurring {
        let period = schedule
            .period_ms_from(ideal_ms, anchor_ms)
            .unwrap_or(86_400_000);
        ideal_ms.saturating_add(recurring_jitter_offset(id, period))
    } else {
        let tz = resolve_timezone(schedule.timezone()).unwrap_or_else(|_| TimeZone::system());
        ideal_ms.saturating_add(one_shot_jitter_offset(id, ideal_ms, &tz))
    }
}

/// Next jittered fire strictly after `from_ms`.
pub fn jittered_fire(
    id: &str,
    schedule: &ParsedSchedule,
    from_ms: i64,
    anchor_ms: i64,
    recurring: bool,
    no_jitter: bool,
) -> Option<i64> {
    let ideal = schedule.next_ideal_after(from_ms, anchor_ms)?;
    Some(apply_jitter(
        id, schedule, ideal, anchor_ms, recurring, no_jitter,
    ))
}

/// Coalesce missed recurring fires: count all jittered slots `<= now_ms`,
/// starting with the already-due `first_slot` (at least 1).
#[allow(clippy::too_many_arguments)]
pub fn coalesced_slots(
    id: &str,
    schedule: &ParsedSchedule,
    anchor_ms: i64,
    first_slot: i64,
    now_ms: i64,
    recurring: bool,
    no_jitter: bool,
    max_count: usize,
) -> (usize, i64) {
    let mut count = 1usize;
    let mut last = first_slot;
    let mut cursor = first_slot;
    while count < max_count.max(1) {
        let next = match jittered_fire(id, schedule, cursor, anchor_ms, recurring, no_jitter) {
            Some(next) if next > cursor => next,
            _ => break,
        };
        if next > now_ms {
            break;
        }
        count += 1;
        last = next;
        cursor = next;
    }
    (count, last)
}

/// Whether a due recurring job is stale (> 7 days old unless disabled).
pub fn is_stale(created_at_ms: i64, now_ms: i64, no_stale: bool) -> bool {
    !no_stale && now_ms.saturating_sub(created_at_ms) >= STALE_AFTER_MS
}

/// Catch-up window for one due job: one-shot uses a fixed 120 s grace; recurring
/// uses half-period clamped 120 s..2 h, or `grace_minutes` (`0` = never).
pub fn catch_up_window_for(
    schedule: &ParsedSchedule,
    recurring: bool,
    grace_minutes: Option<u32>,
    anchor_ms: i64,
    ideal_or_slot_ms: i64,
) -> i64 {
    if !recurring {
        return ONE_SHOT_GRACE_MS;
    }
    if let Some(minutes) = grace_minutes {
        return (minutes as i64).saturating_mul(60_000);
    }
    let period = schedule
        .period_ms_from(ideal_or_slot_ms, anchor_ms)
        .unwrap_or(86_400_000);
    catch_up_window_ms(period)
}
