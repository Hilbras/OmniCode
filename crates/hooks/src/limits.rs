//! Pinned hook limits (spec 0024a): timeouts, env cap, continuation cap and
//! heartbeat interval.

/// Default hook timeout when `timeout` is omitted.
pub const DEFAULT_TIMEOUT_SECS: u64 = 30;
/// Minimum configured timeout.
pub const MIN_TIMEOUT_SECS: u64 = 1;
/// Maximum configured timeout (10 minutes).
pub const MAX_TIMEOUT_SECS: u64 = 600;
/// Maximum environment entries per hook rule.
pub const MAX_ENV_ENTRIES: usize = 64;
/// Grace period between SIGTERM and SIGKILL on timeout.
pub const KILL_GRACE_MS: u64 = 100;
/// Stop hook continuation cap per active turn.
pub const STOP_CONTINUATION_CAP: u32 = 8;
/// SessionHeartbeat interval (60 s; only armed when configured).
pub const HEARTBEAT_INTERVAL_MS: u64 = 60_000;
/// Client type carried in every hook payload base.
pub const CLIENT_TYPE: &str = "omnicode_code_cli";
/// Maximum captured bytes per stdout/stderr stream.
pub const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
/// Maximum tool output excerpt included in PostToolUse payloads.
pub const TOOL_OUTPUT_EXCERPT_CHARS: usize = 2000;
