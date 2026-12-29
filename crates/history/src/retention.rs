//! Oldest-first turn retention (spec 0023a).

use crate::limits::RetentionPolicy;
use crate::snapshot::TurnRecord;
use crate::{HistoryStore, Result};

/// Drop the oldest records so at most `policy.max_turns` remain. Returns the
/// number of pruned records.
pub fn prune_records(records: &mut Vec<TurnRecord>, policy: RetentionPolicy) -> usize {
    let keep = policy.max_turns;
    if records.len() <= keep {
        return 0;
    }
    let drop_count = records.len() - keep;
    records.drain(0..drop_count);
    drop_count
}

/// Apply retention to a store's `turns.jsonl` (no-op when nothing to prune).
pub fn prune_store(store: &HistoryStore, policy: RetentionPolicy) -> Result<usize> {
    let mut turns = store.read_turns()?;
    let pruned = prune_records(&mut turns, policy);
    if pruned > 0 {
        store.rewrite_turns(&turns)?;
    }
    Ok(pruned)
}
