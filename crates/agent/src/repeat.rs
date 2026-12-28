//! Repeat breaker (spec 0018b): fingerprints identical tool calls and returns
//! a reminder at the soft threshold and a hard stop at the hard cap.

use omnicode_providers::ToolCallOut;

/// Reminder text injected when the same tool call repeats.
pub const REPEAT_REMINDER_TEXT: &str = "The same tool call has been repeated several times in a row with the same arguments. Change the approach or arguments instead of repeating it, or report the blocker.";

/// Canonical fingerprint for one tool call (`name` + JSON args).
pub fn fingerprint(call: &ToolCallOut) -> String {
    format!("{}:{}", call.name, call.args)
}

/// Outcome of observing one response's tool calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepeatDecision {
    None,
    Remind { streak: usize, tool: String },
    Stop { streak: usize, tool: String },
}

/// Tracks consecutive identical tool calls across steps.
#[derive(Debug, Default)]
pub struct RepeatTracker {
    last: Option<String>,
    last_name: String,
    streak: usize,
}

impl RepeatTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Observe one response's tool calls in order and return the strongest
    /// decision (hard stop wins over reminder).
    pub fn observe(
        &mut self,
        calls: &[ToolCallOut],
        reminder_cap: usize,
        hard_cap: usize,
        enabled: bool,
    ) -> RepeatDecision {
        if calls.is_empty() {
            return RepeatDecision::None;
        }
        let mut decision = RepeatDecision::None;
        for call in calls {
            let key = fingerprint(call);
            if self.last.as_deref() == Some(key.as_str()) {
                self.streak += 1;
            } else {
                self.last = Some(key);
                self.last_name = call.name.clone();
                self.streak = 1;
            }
            if !enabled {
                continue;
            }
            if hard_cap > 0 && self.streak >= hard_cap {
                decision = RepeatDecision::Stop {
                    streak: self.streak,
                    tool: self.last_name.clone(),
                };
            } else if reminder_cap > 0
                && self.streak >= reminder_cap
                && !matches!(decision, RepeatDecision::Stop { .. })
            {
                // Remind once at the threshold (not on every later repeat).
                if self.streak == reminder_cap {
                    decision = RepeatDecision::Remind {
                        streak: self.streak,
                        tool: self.last_name.clone(),
                    };
                }
            }
        }
        decision
    }

    pub fn streak(&self) -> usize {
        self.streak
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(name: &str, args: serde_json::Value) -> ToolCallOut {
        ToolCallOut {
            id: "c".into(),
            name: name.into(),
            args,
        }
    }

    #[test]
    fn reminder_then_hard_stop_on_repeated_fingerprint() {
        let mut tracker = RepeatTracker::new();
        let repeated = vec![call("Read", json!({"path": "a.txt"}))];
        assert_eq!(tracker.observe(&repeated, 2, 4, true), RepeatDecision::None);
        assert!(matches!(
            tracker.observe(&repeated, 2, 4, true),
            RepeatDecision::Remind { streak: 2, .. }
        ));
        assert_eq!(tracker.observe(&repeated, 2, 4, true), RepeatDecision::None);
        assert!(matches!(
            tracker.observe(&repeated, 2, 4, true),
            RepeatDecision::Stop { streak: 4, .. }
        ));
        // A different call resets the streak.
        assert_eq!(
            tracker.observe(&[call("Read", json!({"path": "b.txt"}))], 2, 4, true),
            RepeatDecision::None
        );
        assert_eq!(tracker.streak(), 1);
        // Disabled breaker never acts.
        let mut off = RepeatTracker::new();
        for _ in 0..5 {
            assert_eq!(off.observe(&repeated, 2, 4, false), RepeatDecision::None);
        }
    }
}
