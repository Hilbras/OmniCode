//! Table tests for cron parsing, DST/timezone next-fire, jitter, catch-up and
//! coalescing math (spec 0020c).

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use omnicode_cron::expr::cron_human;
use omnicode_cron::schedule::{ParsedSchedule, parse_schedule};
use omnicode_cron::{
    apply_jitter, catch_up_window_for, catch_up_window_ms, coalesced_slots, fraction_from_id,
    is_stale, jittered_fire, next_after_in_tz, parse_cron,
};

fn ms(y: i16, mo: i8, d: i8, h: i8, mi: i8, s: i8, tz_name: &str) -> i64 {
    let tz = TimeZone::get(tz_name).unwrap();
    DateTime::new(y, mo, d, h, mi, s, 0)
        .unwrap()
        .to_zoned(tz)
        .unwrap()
        .timestamp()
        .as_millisecond()
}

#[test]
fn cron_parser_table() {
    let all = parse_cron("* * * * *").unwrap();
    assert_eq!(all.minutes.len(), 60);
    assert_eq!(all.hours.len(), 24);
    assert_eq!(all.days_of_month.len(), 31);
    assert_eq!(all.months.len(), 12);
    assert_eq!(all.days_of_week.len(), 7);
    assert!(all.dom_wildcard && all.dow_wildcard);

    let p = parse_cron("*/15 9-17 * * 1-5").unwrap();
    assert_eq!(
        p.minutes.iter().copied().collect::<Vec<_>>(),
        vec![0, 15, 30, 45]
    );
    assert_eq!(
        p.hours.iter().copied().collect::<Vec<_>>(),
        vec![9, 10, 11, 12, 13, 14, 15, 16, 17]
    );
    assert_eq!(
        p.days_of_week.iter().copied().collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5]
    );

    let names = parse_cron("5 9 1 JAN-MAR MON-FRI").unwrap();
    assert_eq!(
        names.months.iter().copied().collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert_eq!(
        names.days_of_week.iter().copied().collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5]
    );
    // Sunday=7 normalizes to 0.
    let sun = parse_cron("0 0 * * 7").unwrap();
    assert!(sun.days_of_week.contains(&0));
    // Single-value step means value..max.
    let stepped = parse_cron("5/10 * * * *").unwrap();
    assert_eq!(
        stepped.minutes.iter().copied().collect::<Vec<_>>(),
        vec![5, 15, 25, 35, 45, 55]
    );

    for bad in [
        "",
        "* * * *",
        "* * * * * *",
        "60 * * * *",
        "* 24 * * *",
        "0 0 0 * *",
        "0 0 * 13 *",
        "0 0 * * 8",
        "*/0 * * * *",
        "1,,2 * * * *",
        "1- * * * *",
        "5-1 * * * *",
        "0 0 * FOO *",
        "0 0 * * FUNDAY",
    ] {
        assert!(parse_cron(bad).is_err(), "expected error for {bad:?}");
    }
}

#[test]
fn next_fire_utc_timezone_and_strict_after() {
    let expr = parse_cron("0 9 * * *").unwrap();
    let utc = TimeZone::get("UTC").unwrap();
    let from = ms(2026, 1, 1, 8, 30, 0, "UTC");
    let next = next_after_in_tz(&expr, from, &utc).unwrap();
    assert_eq!(next, ms(2026, 1, 1, 9, 0, 0, "UTC"));
    // Strictly after: from the exact fire minute -> next day.
    let next2 = next_after_in_tz(&expr, next, &utc).unwrap();
    assert_eq!(next2, ms(2026, 1, 2, 9, 0, 0, "UTC"));

    // Same timezone pin: 09:00 New York (EST, UTC-5) = 14:00 UTC.
    let ny = TimeZone::get("America/New_York").unwrap();
    let from_utc = ms(2026, 1, 1, 8, 30, 0, "UTC");
    assert_eq!(
        next_after_in_tz(&expr, from_utc, &ny).unwrap(),
        ms(2026, 1, 1, 9, 0, 0, "America/New_York")
    );
    assert_eq!(
        ms(2026, 1, 1, 9, 0, 0, "America/New_York"),
        ms(2026, 1, 1, 14, 0, 0, "UTC")
    );
}

#[test]
fn dst_spring_forward_and_fall_back_are_safe() {
    let ny = TimeZone::get("America/New_York").unwrap();
    // Spring forward 2024-03-10: 02:30 does not exist; compatible resolution
    // shifts it to 03:30 EDT (07:30 UTC).
    let expr = parse_cron("30 2 * * *").unwrap();
    let from = ms(2024, 3, 9, 12, 0, 0, "America/New_York");
    let next = next_after_in_tz(&expr, from, &ny).unwrap();
    assert_eq!(next, ms(2024, 3, 10, 7, 30, 0, "UTC"));
    let next2 = next_after_in_tz(&expr, next, &ny).unwrap();
    assert_eq!(next2, ms(2024, 3, 11, 2, 30, 0, "America/New_York"));

    // Fall back 2024-11-03: 01:30 is ambiguous; compatible picks the earlier
    // (EDT, UTC-4) occurrence = 05:30 UTC.
    let amb = parse_cron("30 1 * * *").unwrap();
    let from = ms(2024, 11, 3, 0, 0, 0, "America/New_York");
    let next = next_after_in_tz(&amb, from, &ny).unwrap();
    assert_eq!(next, ms(2024, 11, 3, 5, 30, 0, "UTC"));
}

#[test]
fn day_of_month_or_day_of_week_semantics() {
    let expr = parse_cron("0 0 13 * 5").unwrap();
    let utc = TimeZone::get("UTC").unwrap();
    // 2026-01-01 is Thursday; 2026-01-02 is Friday (DOW branch matches).
    let from = ms(2026, 1, 1, 12, 0, 0, "UTC");
    assert_eq!(
        next_after_in_tz(&expr, from, &utc).unwrap(),
        ms(2026, 1, 2, 0, 0, 0, "UTC")
    );
}

#[test]
fn schedules_parse_duration_every_phrase_and_iso() {
    let dur = parse_schedule("30m", None).unwrap();
    assert_eq!(dur.human_schedule(true), "every 30 minutes");
    assert!(matches!(
        dur,
        ParsedSchedule::Duration {
            interval_ms: 1_800_000,
            ..
        }
    ));

    let dur2 = parse_schedule("1h30m", None).unwrap();
    assert_eq!(dur2.human_schedule(true), "every 90 minutes");

    let five = parse_schedule("every 5 minutes", None).unwrap();
    assert_eq!(five.human_schedule(true), "every 5 minutes");

    let mon = parse_schedule("every monday 9am", Some("UTC")).unwrap();
    assert_eq!(mon.human_schedule(true), "every Monday at 09:00");
    let from = ms(2026, 1, 1, 0, 0, 0, "UTC"); // Thursday
    assert_eq!(
        mon.next_ideal_after(from, from).unwrap(),
        ms(2026, 1, 5, 9, 0, 0, "UTC")
    );

    let weekday = parse_schedule("every weekday at 9:30am", Some("UTC")).unwrap();
    assert_eq!(weekday.human_schedule(true), "every weekday at 09:30");
    assert_eq!(
        weekday
            .next_ideal_after(ms(2026, 1, 2, 10, 0, 0, "UTC"), 0)
            .unwrap(),
        ms(2026, 1, 5, 9, 30, 0, "UTC")
    );

    let iso = parse_schedule("2026-01-02T03:04:05Z", None).unwrap();
    assert!(iso.human_schedule(false).starts_with("once at "));
    assert_eq!(
        iso.next_ideal_after(ms(2026, 1, 1, 0, 0, 0, "UTC"), 0)
            .unwrap(),
        ms(2026, 1, 2, 3, 4, 5, "UTC")
    );
    assert_eq!(
        iso.next_ideal_after(ms(2026, 1, 3, 0, 0, 0, "UTC"), 0),
        None
    );

    // Naive ISO uses the pinned timezone.
    let naive = parse_schedule("2026-01-02T09:00:00", Some("America/New_York")).unwrap();
    assert_eq!(
        naive.next_ideal_after(0, 0).unwrap(),
        ms(2026, 1, 2, 9, 0, 0, "America/New_York")
    );

    assert!(parse_schedule("", None).is_err());
    assert!(parse_schedule("every frobnicate", None).is_err());
    assert!(parse_schedule("* * * * *", Some("Not/AZone")).is_err());
}

#[test]
fn human_schedule_copy_matches_old_patterns() {
    assert_eq!(
        cron_human(&parse_cron("* * * * *").unwrap()),
        "every minute"
    );
    assert_eq!(
        cron_human(&parse_cron("*/5 * * * *").unwrap()),
        "every 5 minutes"
    );
    assert_eq!(
        cron_human(&parse_cron("15 * * * *").unwrap()),
        "at minute 15 of every hour"
    );
    assert_eq!(
        cron_human(&parse_cron("0 */2 * * *").unwrap()),
        "every 2 hours at minute 00"
    );
    assert_eq!(
        cron_human(&parse_cron("30 14 * * *").unwrap()),
        "at 14:30 every day"
    );
    assert_eq!(
        cron_human(&parse_cron("0 9 * * 1-5").unwrap()),
        "at 09:00 on weekdays"
    );
    assert_eq!(
        cron_human(&parse_cron("0 9 * * 0,6").unwrap()),
        "at 09:00 on weekends"
    );
    assert_eq!(
        cron_human(&parse_cron("0 9 * * 1").unwrap()),
        "at 09:00 on Monday"
    );
    assert_eq!(cron_human(&parse_cron("0 9 15 * *").unwrap()), "0 9 15 * *");
    assert_eq!(
        cron_human(&parse_cron("5 4 3 2 *").unwrap()),
        "at 04:05 on day 3 of February"
    );
    assert_eq!(
        cron_human(&parse_cron("1,2 3 * * *").unwrap()),
        "1,2 3 * * *"
    );
    // Duration / ISO human copy.
    assert_eq!(
        parse_schedule("2h", None).unwrap().human_schedule(true),
        "every 2 hours"
    );
    assert_eq!(
        parse_schedule("45s", None).unwrap().human_schedule(true),
        "every 45 seconds"
    );
    let iso = parse_schedule("2026-01-02T09:00:00", Some("UTC")).unwrap();
    assert_eq!(
        iso.human_schedule(false),
        "once at 2026-01-02T09:00:00+00:00"
    );
}

#[test]
fn jitter_bounds_determinism_and_no_jitter() {
    let utc = TimeZone::get("UTC").unwrap();
    let parsed = parse_schedule("*/5 * * * *", Some("UTC")).unwrap();
    let ideal = ms(2024, 6, 1, 12, 5, 0, "UTC");
    let a = apply_jitter("aaaaaaaa", &parsed, ideal, ideal, true, false);
    let b = apply_jitter("11111111", &parsed, ideal, ideal, true, false);
    assert!((ideal..=ideal + 30_000).contains(&a), "a={a}");
    assert!((ideal..=ideal + 30_000).contains(&b), "b={b}");
    assert_ne!(a, b);
    assert_eq!(
        a,
        apply_jitter("aaaaaaaa", &parsed, ideal, ideal, true, false)
    );
    assert_eq!(
        apply_jitter("aaaaaaaa", &parsed, ideal, ideal, true, true),
        ideal
    );

    let daily = parse_schedule("0 9 * * *", Some("UTC")).unwrap();
    let ideal9 = ms(2024, 6, 1, 9, 0, 0, "UTC");
    let d = apply_jitter("aaaaaaaa", &daily, ideal9, ideal9, true, false);
    assert!(d >= ideal9 && d <= ideal9 + 15 * 60_000);
    assert_eq!(
        apply_jitter("non-hex-id", &parsed, ideal, ideal, true, false),
        apply_jitter("non-hex-id", &parsed, ideal, ideal, true, false)
    );

    // One-shot at :00 / :30 moves forward by at most 90 s; other minutes none.
    let one = parse_schedule("2024-06-01T14:00:00Z", None).unwrap();
    let ideal14 = ms(2024, 6, 1, 14, 0, 0, "UTC");
    let j = apply_jitter("aaaaaaaa", &one, ideal14, ideal14, false, false);
    assert!((ideal14..=ideal14 + 90_000).contains(&j), "j={j}");
    assert_eq!(
        apply_jitter("aaaaaaaa", &one, ideal14, ideal14, false, true),
        ideal14
    );
    let half = parse_schedule("2024-06-01T14:30:00Z", None).unwrap();
    let ideal30 = ms(2024, 6, 1, 14, 30, 0, "UTC");
    let j30 = apply_jitter("aaaaaaaa", &half, ideal30, ideal30, false, false);
    assert!((ideal30..=ideal30 + 90_000).contains(&j30));
    let odd = parse_schedule("2024-06-01T14:07:00Z", None).unwrap();
    let ideal07 = ms(2024, 6, 1, 14, 7, 0, "UTC");
    assert_eq!(
        apply_jitter("aaaaaaaa", &odd, ideal07, ideal07, false, false),
        ideal07
    );
    let _ = utc;

    assert!((0.0..1.0).contains(&fraction_from_id("aaaaaaaa")));
    assert_eq!(
        fraction_from_id("aaaaaaaa"),
        0xaaaa_aaaa_u32 as f64 / 4294967296.0
    );
}

#[test]
fn catch_up_window_and_coalescing_math() {
    assert_eq!(catch_up_window_ms(60_000), 120_000);
    assert_eq!(catch_up_window_ms(300_000), 150_000);
    assert_eq!(catch_up_window_ms(4 * 3_600_000), 2 * 3_600_000);
    let cron = parse_schedule("*/5 * * * *", Some("UTC")).unwrap();
    assert_eq!(catch_up_window_for(&cron, true, None, 0, 0), 150_000);
    assert_eq!(catch_up_window_for(&cron, true, Some(0), 0, 0), 0);
    assert_eq!(catch_up_window_for(&cron, true, Some(10), 0, 0), 600_000);
    let one = parse_schedule("2026-01-01T00:00:00Z", None).unwrap();
    assert_eq!(catch_up_window_for(&one, false, None, 0, 0), 120_000);

    // Every-minute schedule: wake 100 s after the first missed slot -> coalesce 2.
    let min = parse_schedule("* * * * *", Some("UTC")).unwrap();
    let anchor = ms(2026, 1, 1, 12, 0, 0, "UTC");
    let first_slot = anchor + 60_000;
    let now = first_slot + 100_000; // 12:02:40
    let (count, last) = coalesced_slots("aaaaaaaa", &min, anchor, first_slot, now, true, true, 100);
    assert_eq!(count, 2);
    assert_eq!(last, anchor + 120_000);

    assert!(!is_stale(1_000, 1_000 + 6 * 86_400_000, false));
    assert!(is_stale(1_000, 1_000 + 7 * 86_400_000, false));
    assert!(!is_stale(1_000, 1_000 + 8 * 86_400_000, true));

    // Duration first fire anchors at creation + interval.
    let dur = parse_schedule("30m", None).unwrap();
    assert_eq!(
        dur.next_ideal_after(1_000, 1_000).unwrap(),
        1_000 + 1_800_000
    );
    assert_eq!(
        jittered_fire("aaaaaaaa", &dur, 1_000, 1_000, true, true),
        Some(1_000 + 1_800_000)
    );
}
