//! Intent-ack stall guard (spec 0018b): conservative detection of a short
//! progress note that announces more work while emitting no tool call.

/// Nudge injected when the model stops with an open-ended progress note.
pub const STALL_NUDGE_TEXT: &str = "Continue the task now: take the next concrete step with a tool. Do not restate status or ask what to do next — the work is still in progress.";

/// Strong completion markers; a response containing one is final.
const FINALIZED: [&str; 6] = [
    "all done",
    "task complete",
    "fully complete",
    "tests pass",
    "implementation is complete",
    "deliverable is ready",
];

/// Explicit next-action / partial-status markers.
const NEXT_ACTION: [&str; 17] = [
    "next",
    "now",
    "then",
    "after that",
    "afterwards",
    "i'll",
    "i will",
    "let me",
    "going to",
    "about to",
    "still need to",
    "need to",
    "continue",
    "proceeding",
    "working on",
    "so far",
    "up next",
];

/// Whether a final assistant text is an intent acknowledgement ("I did X; next
/// I'll do Y") rather than a real final report.
pub fn is_intent_ack_text(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 1_200 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if FINALIZED.iter().any(|marker| lower.contains(marker)) {
        return false;
    }
    let open_ending = lower.ends_with("...") || lower.ends_with('…') || lower.ends_with(':');
    let partial_status =
        lower.contains("so next") || lower.contains("to do") || lower.contains("remaining");
    open_ending
        || partial_status
        || NEXT_ACTION.iter().any(|marker| {
            lower
                .split(|c: char| !c.is_alphanumeric() && c != '\'')
                .collect::<Vec<_>>()
                .windows(marker.split(' ').count())
                .any(|words| words.join(" ") == *marker)
        })
}

/// Whether the stall guard should nudge the turn.
pub fn should_nudge(text: &str, nudges_used: usize, enabled: bool, cap: usize) -> bool {
    enabled && nudges_used < cap && is_intent_ack_text(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_open_progress_notes_but_not_final_answers() {
        assert!(is_intent_ack_text(
            "I read the config. Next I'll update the parser."
        ));
        assert!(is_intent_ack_text("Working on the tests:"));
        assert!(is_intent_ack_text(
            "Done so far, still need to wire the UI."
        ));
        assert!(!is_intent_ack_text(
            "All done — tests pass and the deliverable is ready."
        ));
        assert!(!is_intent_ack_text("The answer is 42."));
        assert!(!is_intent_ack_text(""));
        assert!(!should_nudge("Next I'll do it", 2, true, 2));
        assert!(should_nudge("Next I'll do it", 0, true, 2));
        assert!(!should_nudge("Next I'll do it", 0, false, 2));
    }
}
