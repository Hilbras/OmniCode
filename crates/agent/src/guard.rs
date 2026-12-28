//! Turn guard orchestrator (spec 0018b): combines stall, repeat, text-loop,
//! runaway and stagnation trackers into one action stream for the turn loop.

use omnicode_providers::{ModelResponse, ToolCallOut};

use crate::limits::GuardConfig;
use crate::repeat::{RepeatDecision, RepeatTracker};
use crate::runaway::{RunawayAction, RunawayTracker};
use crate::stagnation::StagnationCounter;
use crate::text_loop::TextLoopDetector;

/// Action the turn loop should take after a guard observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardAction {
    None,
    Inject { source: &'static str, text: String },
    Stop { guard: &'static str, reason: String },
}

/// Combined guard actions for one accepted assistant response.
#[derive(Debug, Default)]
pub struct ResponseGuardOutcome {
    pub stop: Option<(&'static str, String)>,
    pub injects: Vec<(&'static str, String)>,
}

impl ResponseGuardOutcome {
    fn absorb(&mut self, action: GuardAction) {
        match action {
            GuardAction::None => {}
            GuardAction::Inject { source, text } => self.injects.push((source, text)),
            GuardAction::Stop { guard, reason } => {
                if self.stop.is_none() {
                    self.stop = Some((guard, reason));
                }
            }
        }
    }
}

/// Per-turn guard state.
pub struct TurnGuards {
    cfg: GuardConfig,
    stall_nudges: usize,
    repeat: RepeatTracker,
    text_loop: TextLoopDetector,
    text_loop_signals: usize,
    runaway: RunawayTracker,
    stagnation: StagnationCounter,
}

impl TurnGuards {
    pub fn new(cfg: GuardConfig) -> Self {
        let window = cfg.text_loop_window;
        Self {
            cfg,
            stall_nudges: 0,
            repeat: RepeatTracker::new(),
            text_loop: TextLoopDetector::new(window),
            text_loop_signals: 0,
            runaway: RunawayTracker::new(),
            stagnation: StagnationCounter::default(),
        }
    }

    /// Observe one accepted assistant response's text.
    pub fn on_text(&mut self, text: &str, has_tool_calls: bool) -> GuardAction {
        if self.cfg.text_loop_breaker
            && let Some(signal) = self.text_loop.observe(text)
        {
            self.text_loop_signals += 1;
            if self.text_loop_signals >= self.cfg.text_loop_hard_cap.max(1) {
                return GuardAction::Stop {
                    guard: "text_loop",
                    reason: signal.detail,
                };
            }
            if self.text_loop_signals <= self.cfg.text_loop_reminder_cap {
                return GuardAction::Inject {
                    source: "text_loop",
                    text: crate::text_loop::TEXT_LOOP_REMINDER_TEXT.to_string(),
                };
            }
        }
        if !has_tool_calls
            && crate::stall::should_nudge(
                text,
                self.stall_nudges,
                self.cfg.stall_guard,
                self.cfg.stall_cap,
            )
        {
            self.stall_nudges += 1;
            return GuardAction::Inject {
                source: "stall",
                text: crate::stall::STALL_NUDGE_TEXT.to_string(),
            };
        }
        GuardAction::None
    }

    /// Observe the tool calls of one response (before executing the batch).
    pub fn on_tool_calls(&mut self, calls: &[ToolCallOut]) -> GuardAction {
        match self.repeat.observe(
            calls,
            self.cfg.repeat_reminder_cap,
            self.cfg.repeat_hard_cap,
            self.cfg.repeat_breaker,
        ) {
            RepeatDecision::None => GuardAction::None,
            RepeatDecision::Remind { streak, tool } => GuardAction::Inject {
                source: "repeat_breaker",
                text: format!(
                    "{} (tool {tool} repeated {streak} times)",
                    crate::repeat::REPEAT_REMINDER_TEXT
                ),
            },
            RepeatDecision::Stop { streak, tool } => GuardAction::Stop {
                guard: "repeat_breaker",
                reason: format!("tool {tool} repeated {streak} times"),
            },
        }
    }

    /// Observe one full response: text loop/stall, output runaway, then the
    /// repeat breaker for its tool calls (hard stop wins).
    pub fn observe_response(
        &mut self,
        response: &ModelResponse,
        turn_output_tokens: u64,
    ) -> ResponseGuardOutcome {
        let has_tools = !response.tool_calls.is_empty();
        let mut outcome = ResponseGuardOutcome::default();
        outcome.absorb(self.on_text(&response.text, has_tools));
        outcome.absorb(self.on_usage(turn_output_tokens));
        if outcome.stop.is_none() && has_tools {
            outcome.absorb(self.on_tool_calls(&response.tool_calls));
        }
        outcome
    }

    /// Observe cumulative output tokens for this turn.
    pub fn on_usage(&mut self, turn_output_tokens: u64) -> GuardAction {
        match self
            .runaway
            .check(turn_output_tokens, self.cfg.max_output_tokens)
        {
            RunawayAction::None => GuardAction::None,
            RunawayAction::Remind => GuardAction::Inject {
                source: "runaway",
                text: crate::runaway::RUNAWAY_REMINDER_TEXT.to_string(),
            },
            RunawayAction::Stop => GuardAction::Stop {
                guard: "runaway",
                reason: format!(
                    "output tokens {turn_output_tokens} reached cap {}",
                    self.cfg.max_output_tokens
                ),
            },
        }
    }

    /// Record goal progress for the stagnation counter.
    pub fn record_progress(&mut self, progress: bool) -> usize {
        self.stagnation.record(progress)
    }

    pub fn stagnation_reached(&self) -> bool {
        self.stagnation.limit_reached()
    }
}
