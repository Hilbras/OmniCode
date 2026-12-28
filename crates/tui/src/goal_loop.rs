//! Goal continuation loop + durable-event projection (old `goalService`
//! turn-end driver + `session-event-handler` goal updates).

use omnicode_sdk::tools::goal::{GOAL_CONTINUATION_PROMPT, GoalState, GoalStatus};

use crate::app::{App, TranscriptKind};
use crate::goal_ops::now_ms;

impl App {
    /// After a turn finishes: when an active goal remains, launch a hidden
    /// continuation turn (old goal continuation loop). Repeated idle
    /// continuations pause the goal after 3 turns with no new evidence.
    pub(crate) fn continue_goal_after_turn(&mut self) {
        let Some(goal) = self.state.goal.clone() else {
            return;
        };
        if goal.status != GoalStatus::Active {
            return;
        }
        let handle = match self.with_handle() {
            Ok(handle) => handle,
            Err(_) => return,
        };
        // Budget reached: block the goal with the explicit reason.
        let now = now_ms();
        if goal.budget_report(now).over_budget {
            let reason = format!(
                "Blocked after goal budget reached ({})",
                budget_stop_summary(&goal, now)
            );
            if let Ok(updated) = handle.block_goal(&reason) {
                self.state.goal = Some(updated);
            }
            return;
        }
        let idle = !self.turn_had_tool && self.last_final_text.is_some();
        let repeated_idle =
            self.last_final_text.is_some() && self.last_final_text == self.previous_idle_text;
        if idle && repeated_idle {
            self.goal_no_progress_streak += 1;
        } else {
            self.goal_no_progress_streak = 0;
        }
        self.previous_idle_text = self.last_final_text.clone();
        if self.goal_no_progress_streak >= 3 {
            let reason = "Paused after 3 goal turns with no new evidence";
            if let Ok(updated) = handle.pause_goal(Some(reason)) {
                self.state.goal = Some(updated);
            }
            self.add_transcript(
                TranscriptKind::GoalMarker {
                    headline: "Goal paused after 3 goal turns with no new evidence".to_string(),
                    tone: crate::app::GoalTone::Warning,
                },
                "",
            );
            return;
        }
        // Hidden continuation prompt (model-facing only).
        self.submit_hidden_prompt(GOAL_CONTINUATION_PROMPT);
    }

    /// React to a `goal_updated` / `goal_set` event: update state and append
    /// the lifecycle marker or completion card (old `handleGoalUpdated`).
    pub(crate) fn project_goal_event(&mut self, event: &omnicode_sdk::events::SdkEvent) {
        let payload = &event.payload;
        let actor = crate::goal_ui::event_actor(payload);
        let previous = self.state.goal.clone();
        let next = omnicode_sdk::tools::goal::goal_from_payload(payload);
        self.state.goal = next.clone();
        let actor_str = match actor {
            omnicode_sdk::tools::goal::GoalActor::User => "user",
            omnicode_sdk::tools::goal::GoalActor::Model => "model",
            omnicode_sdk::tools::goal::GoalActor::Runtime => "runtime",
            omnicode_sdk::tools::goal::GoalActor::System => "system",
        };
        if event.kind == "goal_set" {
            return; // `/goal` already printed the `● Goal set` marker.
        }
        let Some(next) = next else {
            // Cleared (cancel or post-completion cleanup).
            return;
        };
        match next.status {
            GoalStatus::Complete => {
                let snapshot = next.snapshot(now_ms());
                self.add_transcript(
                    TranscriptKind::GoalComplete(crate::goal_ui::goal_completion_text(&snapshot)),
                    "",
                );
                self.state.goal = None;
                self.promote_next_queued_goal();
            }
            GoalStatus::Blocked => {
                if actor_str == "model" {
                    return; // the blocked message is the model's own turn text
                }
                self.add_transcript(
                    TranscriptKind::GoalMarker {
                        headline: "Goal blocked".to_string(),
                        tone: crate::app::GoalTone::Warning,
                    },
                    "",
                );
            }
            GoalStatus::Paused => {
                let changed = previous
                    .as_ref()
                    .is_none_or(|p| p.status != GoalStatus::Paused);
                if changed
                    && let Some(headline) = crate::goal_ui::lifecycle_marker(
                        GoalStatus::Paused,
                        next.terminal_reason.as_deref(),
                        Some(actor_str),
                    )
                {
                    self.add_transcript(
                        TranscriptKind::GoalMarker {
                            headline,
                            tone: crate::app::GoalTone::Warning,
                        },
                        "",
                    );
                }
            }
            GoalStatus::Active => {}
        }
    }
}

fn budget_stop_summary(goal: &GoalState, now: u64) -> String {
    let report = goal.budget_report(now);
    let mut parts = Vec::new();
    if report.turn_budget_reached {
        parts.push(format!("turns {}", goal.turns_used));
    }
    if report.token_budget_reached {
        parts.push(format!("tokens {}", goal.tokens_used));
    }
    if report.wall_clock_budget_reached {
        parts.push(format!(
            "wall clock {}",
            omnicode_sdk::tools::goal::format_goal_elapsed(goal.live_wall_clock_ms(now))
        ));
    }
    parts.join(", ")
}
