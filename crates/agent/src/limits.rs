//! Pinned loop-guard limits (spec 0018b). Defaults mirror `[loop_control]`.

/// Maximum logical steps per turn.
pub const DEFAULT_MAX_STEPS: usize = 16;
/// Stall-guard nudges allowed per turn.
pub const STALL_CAP: usize = 2;
/// Repeat streak that injects a reminder.
pub const REPEAT_REMINDER_CAP: usize = 2;
/// Repeat streak that hard-stops the turn (`GuardStopped`).
pub const REPEAT_HARD_CAP: usize = 4;
/// Bounded n-gram window for the text-loop detector.
pub const TEXT_LOOP_WINDOW: usize = 8;
/// Text-loop signals that inject a reminder.
pub const TEXT_LOOP_REMINDER_CAP: usize = 1;
/// Text-loop signals that hard-stop the turn.
pub const TEXT_LOOP_HARD_CAP: usize = 2;
/// Per-turn output token cap before runaway stop.
pub const MAX_OUTPUT_TOKENS: u64 = 32_000;
/// Goal stagnation turns before the counter reports stagnation.
pub const STAGNATION_LIMIT: usize = 3;

/// Resolved guard knobs carried on `AgentConfig`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardConfig {
    pub stall_guard: bool,
    pub stall_cap: usize,
    pub repeat_breaker: bool,
    pub repeat_reminder_cap: usize,
    pub repeat_hard_cap: usize,
    pub text_loop_breaker: bool,
    pub text_loop_window: usize,
    pub text_loop_reminder_cap: usize,
    pub text_loop_hard_cap: usize,
    pub max_output_tokens: u64,
}

impl Default for GuardConfig {
    fn default() -> Self {
        Self {
            stall_guard: true,
            stall_cap: STALL_CAP,
            repeat_breaker: true,
            repeat_reminder_cap: REPEAT_REMINDER_CAP,
            repeat_hard_cap: REPEAT_HARD_CAP,
            text_loop_breaker: true,
            text_loop_window: TEXT_LOOP_WINDOW,
            text_loop_reminder_cap: TEXT_LOOP_REMINDER_CAP,
            text_loop_hard_cap: TEXT_LOOP_HARD_CAP,
            max_output_tokens: MAX_OUTPUT_TOKENS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_table_is_pinned() {
        let table = [
            ("DEFAULT_MAX_STEPS", DEFAULT_MAX_STEPS as u64, 16),
            ("STALL_CAP", STALL_CAP as u64, 2),
            ("REPEAT_REMINDER_CAP", REPEAT_REMINDER_CAP as u64, 2),
            ("REPEAT_HARD_CAP", REPEAT_HARD_CAP as u64, 4),
            ("TEXT_LOOP_WINDOW", TEXT_LOOP_WINDOW as u64, 8),
            ("TEXT_LOOP_REMINDER_CAP", TEXT_LOOP_REMINDER_CAP as u64, 1),
            ("TEXT_LOOP_HARD_CAP", TEXT_LOOP_HARD_CAP as u64, 2),
            ("MAX_OUTPUT_TOKENS", MAX_OUTPUT_TOKENS, 32_000),
            ("STAGNATION_LIMIT", STAGNATION_LIMIT as u64, 3),
        ];
        for (name, actual, expected) in table {
            assert_eq!(actual, expected, "{name} drifted");
        }
        let cfg = GuardConfig::default();
        assert!(cfg.stall_guard && cfg.repeat_breaker && cfg.text_loop_breaker);
        assert_eq!(cfg.stall_cap, STALL_CAP);
        assert_eq!(cfg.repeat_hard_cap, REPEAT_HARD_CAP);
        assert_eq!(cfg.text_loop_window, TEXT_LOOP_WINDOW);
        assert_eq!(cfg.max_output_tokens, MAX_OUTPUT_TOKENS);
    }
}
