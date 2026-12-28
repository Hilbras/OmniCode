//! Lexical memory retrieval (spec 0022b): identifier-aware tokenization,
//! light stemming, coding synonyms, BM25-like scoring, scope/trust/secret
//! gates and an honest budget report `{results, complete, reason}`.

use crate::inject::render_retrieved_entry;
use crate::lexical::{
    Doc, build_doc, normalize_query, query_groups, required_coverage, scope_weight, tf,
    trust_weight,
};
pub use crate::lexical::{index_terms, split_identifiers, stem, tokenize};
use crate::model::{MemoryRecord, MemoryStatus};
use crate::scope::ScopeView;
use crate::store::MemoryStore;
use crate::trust::TrustLevel;
use crate::{MemoryError, limits};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetrievalPurpose {
    ExplicitSearch,
    AutoInject,
    SessionRestore,
}

/// Complete budget configuration for one retrieval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetrievalBudget {
    pub max_results: usize,
    pub max_context_chars: usize,
    pub max_memory_chars: usize,
    pub max_candidates: usize,
    pub max_bytes: Option<usize>,
}

impl RetrievalBudget {
    pub fn for_purpose(purpose: RetrievalPurpose) -> Self {
        if purpose == RetrievalPurpose::AutoInject {
            Self {
                max_results: limits::AUTO_INJECT_MAX_RESULTS,
                max_context_chars: limits::AUTO_INJECT_MAX_CONTEXT_CHARS,
                max_memory_chars: limits::AUTO_INJECT_MAX_MEMORY_CHARS,
                max_candidates: limits::AUTO_INJECT_MAX_CANDIDATES,
                max_bytes: None,
            }
        } else {
            Self {
                max_results: limits::RETRIEVAL_DEFAULT_MAX_RESULTS,
                max_context_chars: limits::RETRIEVAL_DEFAULT_MAX_CONTEXT_CHARS,
                max_memory_chars: limits::RETRIEVAL_DEFAULT_MAX_MEMORY_CHARS,
                max_candidates: limits::RETRIEVAL_DEFAULT_MAX_CANDIDATES,
                max_bytes: None,
            }
        }
    }

    fn clamped(mut self) -> Self {
        self.max_results = self.max_results.clamp(1, 100);
        self.max_context_chars = self.max_context_chars.clamp(64, 100_000);
        self.max_memory_chars = self.max_memory_chars.clamp(32, 20_000);
        self.max_candidates = self.max_candidates.clamp(1, 10_000);
        self.max_bytes = self.max_bytes.map(|bytes| bytes.max(256));
        self
    }
}

/// Budget report attached to every retrieval result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetrievalBudgetReport {
    pub applied: RetrievalBudget,
    pub truncated: bool,
    pub constraints: Vec<String>,
    pub dropped_by_budget: usize,
}

/// One retrieval request.
#[derive(Debug, Clone)]
pub struct RetrievalQuery {
    pub query: String,
    pub view: ScopeView,
    pub purpose: RetrievalPurpose,
    /// Explicit search may include unverified records (labeled); automatic
    /// injection always requires trusted+.
    pub include_unverified: bool,
    pub include_held: bool,
    pub limit: Option<usize>,
    pub budget: Option<RetrievalBudget>,
    pub now: i64,
}

impl RetrievalQuery {
    pub fn explicit(query: impl Into<String>, view: ScopeView, now: i64) -> Self {
        Self {
            query: query.into(),
            view,
            purpose: RetrievalPurpose::ExplicitSearch,
            include_unverified: true,
            include_held: false,
            limit: None,
            budget: None,
            now,
        }
    }

    pub fn auto_inject(query: impl Into<String>, view: ScopeView, now: i64) -> Self {
        Self {
            query: query.into(),
            view,
            purpose: RetrievalPurpose::AutoInject,
            include_unverified: false,
            include_held: false,
            limit: None,
            budget: None,
            now,
        }
    }

    pub fn session_restore(query: impl Into<String>, view: ScopeView, now: i64) -> Self {
        Self {
            query: query.into(),
            view,
            purpose: RetrievalPurpose::SessionRestore,
            include_unverified: true,
            include_held: false,
            limit: None,
            budget: None,
            now,
        }
    }

    pub fn with_include_held(mut self, include_held: bool) -> Self {
        self.include_held = include_held;
        self
    }

    pub fn with_include_unverified(mut self, include_unverified: bool) -> Self {
        self.include_unverified = include_unverified;
        self
    }

    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }

    pub fn with_budget(mut self, budget: RetrievalBudget) -> Self {
        self.budget = Some(budget);
        self
    }
}

/// One ranked result with its score and match count.
#[derive(Debug, Clone, PartialEq)]
pub struct RetrievedMemory {
    pub record: MemoryRecord,
    pub score: f64,
    pub matched_groups: usize,
    pub total_groups: usize,
}

/// Honest retrieval result: `complete` is false whenever query truncation,
/// candidate caps or budget caps mean more matching records may exist.
#[derive(Debug, Clone, PartialEq)]
pub struct RetrievalResult {
    pub results: Vec<RetrievedMemory>,
    pub complete: bool,
    pub reason: Option<String>,
    pub purpose: RetrievalPurpose,
    pub normalized_query: String,
    pub query_terms: Vec<String>,
    pub budget: RetrievalBudgetReport,
}

fn resolve_budget(query: &RetrievalQuery) -> RetrievalBudget {
    let mut budget = query
        .budget
        .clone()
        .unwrap_or_else(|| RetrievalBudget::for_purpose(query.purpose))
        .clamped();
    if let Some(limit) = query.limit {
        budget.max_results = budget.max_results.min(limit.clamp(1, 100));
    }
    budget
}

fn push_constraint(constraints: &mut Vec<String>, code: &str) {
    if !constraints.iter().any(|item| item == code) {
        constraints.push(code.to_string());
    }
}

fn allowed_record(record: &MemoryRecord, query: &RetrievalQuery) -> bool {
    if !record.visible_to(&query.view)
        || record.status != MemoryStatus::Active
        || !record.can_send_to_provider()
        || record.is_expired(query.now)
    {
        return false;
    }
    if record.legal_hold && !query.include_held {
        return false;
    }
    let auto = query.purpose == RetrievalPurpose::AutoInject;
    if auto {
        record.can_inject(query.now)
    } else {
        let min_trust = if query.include_unverified {
            TrustLevel::Unverified
        } else {
            TrustLevel::Trusted
        };
        record.trust.rank() >= min_trust.rank()
    }
}

/// Run lexical retrieval over a store. Secret / expired / inactive records
/// never appear; automatic injection requires trusted+, active, non-expired
/// and non-secret records.
pub fn retrieve(
    store: &MemoryStore,
    query: &RetrievalQuery,
) -> Result<RetrievalResult, MemoryError> {
    let budget = resolve_budget(query);
    let (normalized_query, query_truncated) = normalize_query(&query.query);
    let groups = query_groups(&normalized_query);
    let query_terms: Vec<String> = groups
        .iter()
        .flat_map(|group| group.forms.iter().cloned())
        .collect();
    let mut constraints = Vec::new();
    if query_truncated {
        push_constraint(&mut constraints, "query_truncated");
    }
    if groups.is_empty() {
        return Ok(RetrievalResult {
            results: Vec::new(),
            complete: constraints.is_empty(),
            reason: incomplete_reason(&constraints),
            purpose: query.purpose,
            normalized_query,
            query_terms,
            budget: RetrievalBudgetReport {
                applied: budget,
                truncated: !constraints.is_empty(),
                constraints,
                dropped_by_budget: 0,
            },
        });
    }

    let mut eligible: Vec<MemoryRecord> = store
        .list()?
        .into_iter()
        .filter(|record| allowed_record(record, query))
        .collect();
    // Deterministic candidate order before any candidate cap.
    eligible.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    if eligible.len() > budget.max_candidates {
        eligible.truncate(budget.max_candidates);
        push_constraint(&mut constraints, "max_candidates");
    }

    let docs: Vec<Doc> = eligible.iter().map(build_doc).collect();
    if docs.is_empty() {
        return Ok(RetrievalResult {
            results: Vec::new(),
            complete: constraints.is_empty(),
            reason: incomplete_reason(&constraints),
            purpose: query.purpose,
            normalized_query,
            query_terms,
            budget: RetrievalBudgetReport {
                applied: budget,
                truncated: !constraints.is_empty(),
                constraints,
                dropped_by_budget: 0,
            },
        });
    }
    let total_docs = docs.len() as f64;
    let avgdl = (docs.iter().map(|doc| doc.len as f64).sum::<f64>() / total_docs).max(1.0);
    let (k1, b) = (1.2_f64, 0.75_f64);
    let mut scores = vec![0.0_f64; docs.len()];
    let mut matched = vec![0usize; docs.len()];
    for group in &groups {
        let df = docs.iter().filter(|doc| tf(doc, group) > 0).count();
        if df == 0 {
            continue;
        }
        let idf = (((total_docs - df as f64 + 0.5) / (df as f64 + 0.5)) + 1.0).ln();
        for (index, doc) in docs.iter().enumerate() {
            let frequency = tf(doc, group) as f64;
            if frequency <= 0.0 {
                continue;
            }
            let denom = frequency + k1 * (1.0 - b + b * (doc.len as f64 / avgdl));
            scores[index] += idf * frequency * (k1 + 1.0) / denom;
            matched[index] += 1;
        }
    }
    let needed = required_coverage(groups.len());
    let mut ranked: Vec<RetrievedMemory> = Vec::new();
    for (index, record) in eligible.into_iter().enumerate() {
        if matched[index] < needed {
            continue;
        }
        let score = scores[index]
            + trust_weight(record.trust)
            + scope_weight(&record.scope)
            + if record.retention == crate::Retention::Pinned {
                0.02
            } else {
                0.0
            };
        ranked.push(RetrievedMemory {
            record,
            score: (score * 1_000_000.0).round() / 1_000_000.0,
            matched_groups: matched[index],
            total_groups: groups.len(),
        });
    }
    ranked.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.record.updated_at.cmp(&a.record.updated_at))
            .then_with(|| a.record.id.cmp(&b.record.id))
    });

    let total_ranked = ranked.len();
    let mut kept: Vec<RetrievedMemory> = Vec::new();
    let mut used_chars = 0usize;
    let mut used_bytes = 0usize;
    let mut dropped = 0usize;
    for (index, item) in ranked.into_iter().enumerate() {
        if kept.len() >= budget.max_results {
            dropped += total_ranked - index;
            push_constraint(&mut constraints, "max_results");
            break;
        }
        let rendered = render_retrieved_entry(&item.record, budget.max_memory_chars);
        let clipped = item.record.content.chars().count() > budget.max_memory_chars;
        if clipped {
            push_constraint(&mut constraints, "max_memory_chars");
        }
        let separator = if kept.is_empty() { 0 } else { 1 };
        let chars = rendered.chars().count() + separator;
        let bytes = rendered.len() + separator;
        if !kept.is_empty() && used_chars + chars > budget.max_context_chars {
            dropped += 1;
            push_constraint(&mut constraints, "max_context_chars");
            continue;
        }
        if let Some(max_bytes) = budget.max_bytes
            && !kept.is_empty()
            && used_bytes + bytes > max_bytes
        {
            dropped += 1;
            push_constraint(&mut constraints, "max_bytes");
            continue;
        }
        used_chars += chars;
        used_bytes += bytes;
        kept.push(item);
    }
    let complete = constraints.is_empty();
    Ok(RetrievalResult {
        results: kept,
        complete,
        reason: incomplete_reason(&constraints),
        purpose: query.purpose,
        normalized_query,
        query_terms,
        budget: RetrievalBudgetReport {
            applied: budget,
            truncated: !complete,
            constraints,
            dropped_by_budget: dropped,
        },
    })
}

fn incomplete_reason(constraints: &[String]) -> Option<String> {
    (!constraints.is_empty()).then(|| format!("incomplete: {}", constraints.join(", ")))
}
