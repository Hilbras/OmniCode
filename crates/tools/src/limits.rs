//! Pinned tool limits (spec 0021): one module for Read budgets, search
//! pagination/timeout caps and Bash timeouts.

/// Read default budget (characters, including prefixes and status).
pub const READ_DEFAULT_MAX_CHARS: usize = 100_000;
/// Read hard maximum budget requested via `max_chars`.
pub const READ_MAX_CHARS: usize = 500_000;

/// Grep default `head_limit` (0 = unlimited is a caller opt-in).
pub const GREP_DEFAULT_HEAD_LIMIT: usize = 250;
/// Glob default `head_limit` (0 = unlimited is a caller opt-in).
pub const GLOB_DEFAULT_HEAD_LIMIT: usize = 100;
/// Search wall-clock budget before partial-results warning.
pub const SEARCH_TIMEOUT_MS: u64 = 20_000;
/// Search output cap before the incomplete-result warning.
pub const SEARCH_MAX_OUTPUT_BYTES: usize = 10 * 1024 * 1024;
/// Largest file Grep reads (larger files are skipped).
pub const SEARCH_MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// Glob complete-path page budget (characters); larger pages paginate/spill.
pub const GLOB_PAGE_CHARS: usize = 32_000;

/// Bash foreground default timeout.
pub const BASH_FG_TIMEOUT_MS: u64 = 60_000;
/// Bash maximum foreground timeout.
pub const BASH_MAX_TIMEOUT_MS: u64 = 300_000;
/// Grace period between SIGTERM and SIGKILL.
pub const BASH_KILL_GRACE_MS: u64 = 5_000;
/// Background Bash default timeout (10 minutes).
pub const BASH_BG_DEFAULT_TIMEOUT_MS: u64 = 600_000;
/// Background Bash maximum timeout (24 hours).
pub const BASH_BG_MAX_TIMEOUT_MS: u64 = 24 * 60 * 60 * 1000;
/// Captured stdout/stderr bytes per Bash task.
pub const BASH_OUTPUT_CAPTURE_BYTES: usize = 64 * 1024;

/// Cron tools: prompt budget (UTF-8 bytes), per-session cap, preview budget
/// and id length (spec 0020d).
pub const CRON_MAX_PROMPT_BYTES: usize = 8 * 1024;
pub const CRON_MAX_JOBS: usize = 50;
pub const CRON_PROMPT_PREVIEW_BYTES: usize = 200;
pub const CRON_ID_LEN: usize = 8;

/// TaskList default/max limit and WaitFor ceiling (spec 0020a).
pub const TASK_LIST_DEFAULT_LIMIT: usize = 20;
pub const TASK_LIST_MAX_LIMIT: usize = 100;
pub const WAIT_FOR_MAX_TIMEOUT_S: u64 = 90;

/// Git worktree command timeout.
pub const GIT_WORKTREE_TIMEOUT_MS: u64 = 20_000;
/// Git worktree output cap (characters).
pub const GIT_WORKTREE_MAX_OUTPUT_CHARS: usize = 65_536;

/// FetchURL default extracted-text budget.
pub const FETCH_URL_DEFAULT_MAX_CHARS: usize = 50_000;
/// FetchURL hard maximum extracted-text budget.
pub const FETCH_URL_MAX_CHARS: usize = 200_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_pinned() {
        assert_eq!(READ_DEFAULT_MAX_CHARS, 100_000);
        assert_eq!(READ_MAX_CHARS, 500_000);
        assert_eq!(GREP_DEFAULT_HEAD_LIMIT, 250);
        assert_eq!(GLOB_DEFAULT_HEAD_LIMIT, 100);
        assert_eq!(SEARCH_TIMEOUT_MS, 20_000);
        assert_eq!(SEARCH_MAX_OUTPUT_BYTES, 10 * 1024 * 1024);
        assert_eq!(BASH_FG_TIMEOUT_MS, 60_000);
        assert_eq!(BASH_MAX_TIMEOUT_MS, 300_000);
        assert_eq!(BASH_KILL_GRACE_MS, 5_000);
        assert_eq!(TASK_LIST_DEFAULT_LIMIT, 20);
        assert_eq!(TASK_LIST_MAX_LIMIT, 100);
        assert_eq!(WAIT_FOR_MAX_TIMEOUT_S, 90);
        assert_eq!(CRON_MAX_PROMPT_BYTES, 8192);
        assert_eq!(CRON_MAX_JOBS, 50);
        assert_eq!(CRON_PROMPT_PREVIEW_BYTES, 200);
        assert_eq!(CRON_ID_LEN, 8);
    }
}
