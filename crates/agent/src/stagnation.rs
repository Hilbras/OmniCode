//! Progress stagnation counter for goal-driven turns (spec 0018b).

use crate::limits::STAGNATION_LIMIT;

/// Tracks consecutive no-progress turns (used by goal continuations).
#[derive(Debug, Clone)]
pub struct StagnationCounter {
    count: usize,
    limit: usize,
}

impl Default for StagnationCounter {
    fn default() -> Self {
        Self::new(STAGNATION_LIMIT)
    }
}

impl StagnationCounter {
    pub fn new(limit: usize) -> Self {
        Self { count: 0, limit }
    }

    /// Record whether a turn made verified progress; returns the new streak.
    pub fn record(&mut self, progress: bool) -> usize {
        if progress {
            self.count = 0;
        } else {
            self.count += 1;
        }
        self.count
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn limit_reached(&self) -> bool {
        self.count >= self.limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_no_progress_turns_and_resets_on_progress() {
        let mut counter = StagnationCounter::default();
        assert_eq!(counter.record(false), 1);
        assert_eq!(counter.record(false), 2);
        assert!(!counter.limit_reached());
        assert_eq!(counter.record(false), 3);
        assert!(counter.limit_reached());
        assert_eq!(counter.record(true), 0);
        assert!(!counter.limit_reached());
    }
}
