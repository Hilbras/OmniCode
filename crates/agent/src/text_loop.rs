//! Bounded text-loop detector (spec 0018b): repeated assistant text across
//! steps or a phrase repeated inside one response.

use std::collections::HashMap;

/// Reminder text injected when a text loop is detected.
pub const TEXT_LOOP_REMINDER_TEXT: &str = "Repeated text detected. Stop repeating yourself and either take the next concrete action with a tool or give a concise final answer.";

/// One detected repetition signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextLoopSignal {
    pub detail: String,
}

/// Bounded detector (O(window) memory; scans at most 2000 words per response).
#[derive(Debug)]
pub struct TextLoopDetector {
    window: usize,
    last_text: String,
    streak: usize,
}

impl TextLoopDetector {
    pub fn new(window: usize) -> Self {
        Self {
            window: window.clamp(2, 8),
            last_text: String::new(),
            streak: 0,
        }
    }

    /// Observe one assistant response's visible text.
    pub fn observe(&mut self, text: &str) -> Option<TextLoopSignal> {
        let normalized = normalize(text);
        if normalized.is_empty() {
            return None;
        }
        if normalized == self.last_text {
            self.streak += 1;
        } else {
            self.last_text = normalized.clone();
            self.streak = 1;
        }
        if self.streak >= 2 {
            return Some(TextLoopSignal {
                detail: format!("identical response text repeated {} times", self.streak),
            });
        }
        repeated_ngram(&normalized, self.window).map(|(phrase, count)| TextLoopSignal {
            detail: format!("phrase repeated {count} times: {phrase}"),
        })
    }
}

fn normalize(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn repeated_ngram(text: &str, window: usize) -> Option<(String, usize)> {
    let words: Vec<&str> = text.split_whitespace().take(2_000).collect();
    if words.len() < window * 3 {
        return None;
    }
    let mut counts: HashMap<&[&str], usize> = HashMap::new();
    for chunk in words.windows(window) {
        let count = counts.entry(chunk).or_insert(0);
        *count += 1;
        if *count >= 3 {
            return Some((chunk.join(" "), *count));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_repeated_phrase_and_identical_steps() {
        let phrase = "the loop keeps repeating the same old thing";
        let text = format!("{phrase} {phrase} {phrase}");
        let mut detector = TextLoopDetector::new(8);
        let signal = detector.observe(&text).expect("phrase loop detected");
        assert!(
            signal.detail.contains("repeated 3 times"),
            "{}",
            signal.detail
        );

        let mut detector = TextLoopDetector::new(8);
        assert!(detector.observe("ordinary answer one").is_none());
        assert!(detector.observe("ordinary answer two").is_none());
        let signal = detector
            .observe("ordinary answer two")
            .expect("identical response detected");
        assert!(signal.detail.contains("identical response text"));
    }
}
