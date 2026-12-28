//! Runaway output escalation (spec 0018b): remind at 80% of the per-turn
//! output-token cap, hard-stop at 100%.

/// Reminder text injected when output approaches the cap.
pub const RUNAWAY_REMINDER_TEXT: &str = "Runaway output detected: this turn is approaching its output-token cap. Wrap up with a concise answer or change approach; this reminder is temporary and must not be saved to memory or skills.";

/// Escalation decision for the current turn output usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunawayAction {
    None,
    Remind,
    Stop,
}

/// Tracks one reminder per turn and the cap stop.
#[derive(Debug, Default)]
pub struct RunawayTracker {
    warned: bool,
}

impl RunawayTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check(&mut self, turn_output_tokens: u64, limit: u64) -> RunawayAction {
        if limit == 0 {
            return RunawayAction::None;
        }
        if turn_output_tokens >= limit {
            return RunawayAction::Stop;
        }
        if !self.warned && turn_output_tokens.saturating_mul(5) >= limit.saturating_mul(4) {
            self.warned = true;
            return RunawayAction::Remind;
        }
        RunawayAction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escalates_remind_then_stop_once() {
        let mut tracker = RunawayTracker::new();
        assert_eq!(tracker.check(79, 100), RunawayAction::None);
        assert_eq!(tracker.check(80, 100), RunawayAction::Remind);
        assert_eq!(tracker.check(90, 100), RunawayAction::None);
        assert_eq!(tracker.check(100, 100), RunawayAction::Stop);
        assert_eq!(tracker.check(500, 0), RunawayAction::None);
    }
}
