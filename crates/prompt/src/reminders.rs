//! System-reminder helpers and the date reminder text.

use crate::environment::date_utc;

/// Wrap text as an authoritative harness reminder.
pub fn wrap_system_reminder(text: &str) -> String {
    format!("<system-reminder>\n{}\n</system-reminder>", text.trim())
}

/// The date reminder body: carries only the date (old reminder contract).
pub fn date_reminder_text(now_ms: u64) -> String {
    format!("The current date is {}.", date_utc(now_ms))
}

/// Date reminder wrapped in `<system-reminder>` tags.
pub fn date_reminder(now_ms: u64) -> String {
    wrap_system_reminder(&date_reminder_text(now_ms))
}
