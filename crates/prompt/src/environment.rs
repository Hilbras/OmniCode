//! Environment section: OS, shell, cwd listing, extra dirs, date formatting.

use std::path::Path;

use crate::templates::{Vars, render};

const TEMPLATE: &str = include_str!("text/environment.md");

/// Maximum cwd listing entries rendered into the prompt.
pub const DEFAULT_LISTING_LIMIT: usize = 50;

const VCS_METADATA: [&str; 3] = [".git", ".hg", ".svn"];

pub fn section(vars: &Vars) -> String {
    render(TEMPLATE, vars).trim().to_string()
}

/// Host OS name (std target).
pub fn os_name() -> &'static str {
    std::env::consts::OS
}

/// Shell used for the Bash tool: `$SHELL` when set, else a platform default.
pub fn detect_shell() -> String {
    shell_from_env(std::env::var("SHELL").ok())
}

/// Pure shell resolution helper (testable).
pub fn shell_from_env(shell: Option<String>) -> String {
    match shell
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(shell) => shell,
        None if cfg!(windows) => "Git Bash".to_string(),
        None => "/bin/bash".to_string(),
    }
}

/// Bounded, sorted directory listing for the cwd. Skips VCS metadata and
/// sensitive names; missing/unreadable dir yields a marker instead of an error.
pub fn cwd_listing(cwd: &Path, limit: usize) -> String {
    let Ok(read) = std::fs::read_dir(cwd) else {
        return "(directory listing unavailable)".to_string();
    };
    let mut entries: Vec<(String, bool)> = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if VCS_METADATA.contains(&name.as_str()) || is_sensitive_name(&name) {
            continue;
        }
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        entries.push((name, is_dir));
    }
    entries.sort_by(|a, b| {
        a.0.to_ascii_lowercase()
            .cmp(&b.0.to_ascii_lowercase())
            .then_with(|| a.0.cmp(&b.0))
    });
    let total = entries.len();
    if total == 0 {
        return "(empty directory)".to_string();
    }
    let mut out = String::new();
    for (name, is_dir) in entries.iter().take(limit) {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(name);
        if *is_dir {
            out.push('/');
        }
    }
    if total > limit {
        out.push('\n');
        out.push_str(&format!("… ({} more entries)", total - limit));
    }
    out
}

/// Sensitive file names skipped from generated listings.
pub fn is_sensitive_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == ".env"
        || lower.starts_with(".env.")
        || matches!(
            lower.as_str(),
            "id_rsa" | "id_ed25519" | "id_dsa" | "id_ecdsa"
        )
        || lower.ends_with(".pem")
        || lower.ends_with(".key")
        || lower.ends_with(".p12")
        || lower.ends_with(".pfx")
}

/// UTC date `YYYY-MM-DD` for a Unix-epoch millisecond timestamp.
pub fn date_utc(now_ms: u64) -> String {
    let days = (now_ms / 86_400_000) as i64;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Howard Hinnant's `civil_from_days` (days since 1970-01-01 → y/m/d).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_utc_known_dates() {
        assert_eq!(date_utc(0), "1970-01-01");
        assert_eq!(date_utc(86_400_000), "1970-01-02");
        assert_eq!(date_utc(951_782_400_000), "2000-02-29");
        assert_eq!(date_utc(1_798_156_800_000), "2026-12-25");
    }

    #[test]
    fn shell_from_env_prefers_non_blank() {
        assert_eq!(shell_from_env(Some("/bin/zsh".into())), "/bin/zsh");
        assert_eq!(shell_from_env(Some("  ".into())), detect_shell_default());
        assert_eq!(shell_from_env(None), detect_shell_default());
    }

    fn detect_shell_default() -> String {
        if cfg!(windows) {
            "Git Bash".to_string()
        } else {
            "/bin/bash".to_string()
        }
    }

    #[test]
    fn sensitive_names_and_vcs_are_filtered() {
        for name in [".env", ".env.local", "id_rsa", "server.pem", "a.key"] {
            assert!(is_sensitive_name(name), "{name}");
        }
        for name in ["README.md", "src", ".gitignore", "environment"] {
            assert!(!is_sensitive_name(name), "{name}");
        }
    }
}
