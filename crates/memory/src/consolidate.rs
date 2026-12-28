//! Deterministic consolidation helpers (spec 0022b): relevance selection,
//! content fingerprinting, duplicate detection and supersession — no model
//! calls.

use std::collections::BTreeMap;

use crate::MemoryError;
use crate::model::{MemoryRecord, MemoryStatus};
use crate::retrieve::tokenize;
use crate::store::MemoryStore;

const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "do", "does", "for", "from", "how", "i", "in",
    "is", "it", "of", "on", "or", "that", "the", "to", "was", "we", "what", "when", "where",
    "which", "who", "why", "with",
];

/// One scored relevance selection.
#[derive(Debug, Clone, PartialEq)]
pub struct RelevanceItem<T> {
    pub item: T,
    pub score: f64,
}

fn relevance_terms(text: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for token in tokenize(text) {
        if token.chars().count() < 2 || STOPWORDS.contains(&token.as_str()) {
            continue;
        }
        if !terms.contains(&token) {
            terms.push(token);
        }
    }
    terms
}

/// Deterministic relevance score in `0..=1`: fraction of distinct query terms
/// present in the candidate text.
pub fn relevance_score(query: &str, candidate: &str) -> f64 {
    let query_terms = relevance_terms(query);
    if query_terms.is_empty() {
        return 0.0;
    }
    let candidate_terms = relevance_terms(candidate);
    let matched = query_terms
        .iter()
        .filter(|term| candidate_terms.contains(term))
        .count();
    matched as f64 / query_terms.len() as f64
}

/// Filter and rank items by relevance score (ties keep input order).
pub fn select_relevant<T>(
    query: &str,
    items: impl IntoIterator<Item = T>,
    text_for: impl Fn(&T) -> String,
    min_score: f64,
    limit: usize,
) -> Vec<RelevanceItem<T>> {
    let limit = limit.max(1);
    let mut scored: Vec<(usize, RelevanceItem<T>)> = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        let score = relevance_score(query, &text_for(&item));
        if score >= min_score {
            scored.push((index, RelevanceItem { item, score }));
        }
    }
    scored.sort_by(|a, b| {
        b.1.score
            .partial_cmp(&a.1.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    scored
        .into_iter()
        .take(limit)
        .map(|(_, item)| item)
        .collect()
}

/// Canonical form used for duplicate content detection.
pub fn normalize_for_fingerprint(content: &str) -> String {
    content
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Report of one deterministic duplicate-consolidation pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConsolidationReport {
    pub groups_scanned: usize,
    pub superseded: Vec<(String, String)>,
    pub skipped_held: Vec<String>,
}

/// Collapse active duplicate memories (same `scope_key` and normalized
/// content): keep the highest-trust, then newest, then smallest-id record as
/// the canonical successor and supersede the rest. Legal-hold duplicates are
/// skipped (never mutated) and reported.
pub fn consolidate_duplicates(
    store: &mut MemoryStore,
    now: i64,
) -> Result<ConsolidationReport, MemoryError> {
    let records = store.list()?;
    let mut groups: BTreeMap<(String, String), Vec<MemoryRecord>> = BTreeMap::new();
    for record in records {
        if record.status != MemoryStatus::Active {
            continue;
        }
        let key = (
            record.scope_key.clone(),
            normalize_for_fingerprint(&record.content),
        );
        groups.entry(key).or_default().push(record);
    }
    let mut report = ConsolidationReport::default();
    for (_, mut group) in groups {
        if group.len() < 2 {
            continue;
        }
        report.groups_scanned += 1;
        group.sort_by(|a, b| {
            b.trust
                .rank()
                .cmp(&a.trust.rank())
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        let canonical = group[0].clone();
        for duplicate in group.into_iter().skip(1) {
            if duplicate.legal_hold {
                report.skipped_held.push(duplicate.id);
                continue;
            }
            match store.supersede(&duplicate.id, &canonical.id, now) {
                Ok(_) => report.superseded.push((duplicate.id, canonical.id.clone())),
                Err(MemoryError::LegalHold { .. }) => report.skipped_held.push(duplicate.id),
                Err(error) => return Err(error),
            }
        }
    }
    Ok(report)
}
