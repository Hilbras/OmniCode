//! Lexical helpers for memory retrieval: identifier-aware tokenization,
//! light stemming, coding synonyms and BM25 document scoring.

use std::collections::BTreeMap;

use crate::limits;
use crate::model::MemoryRecord;
use crate::trust::TrustLevel;

const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "but", "by", "did", "do", "does", "for", "from",
    "had", "has", "have", "how", "i", "if", "in", "into", "is", "it", "its", "me", "my", "of",
    "on", "or", "our", "so", "that", "the", "their", "them", "then", "there", "these", "they",
    "this", "to", "was", "we", "were", "what", "when", "where", "which", "who", "will", "with",
    "you", "your",
];

const SYNONYM_GROUPS: &[&[&str]] = &[
    &["repo", "repository"],
    &["db", "database"],
    &["config", "configuration"],
    &["auth", "authentication", "authorization"],
    &["docs", "doc", "documentation"],
    &["dep", "deps", "dependency", "dependencies"],
    &["env", "environment"],
    &["dir", "directory", "folder"],
    &["pkg", "package"],
    &["cmd", "command"],
    &["impl", "implementation"],
    &["perf", "performance"],
    &["func", "function"],
    &["spec", "test", "testing"],
    &["ci", "pipeline"],
    &["k8s", "kubernetes"],
];

const KEEP_AS_IS: &[&str] = &[
    "is", "was", "as", "has", "its", "this", "less", "across", "always", "unless", "process",
    "access", "business",
];

/// Retrieval purpose controls default budgets and trust gates.
#[derive(Debug, Clone)]
pub(crate) struct QueryGroup {
    pub(crate) forms: Vec<String>,
}

/// Split camelCase/HTTPServer/parseJSON into words before tokenizing.
pub fn split_identifiers(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 8);
    for (index, ch) in chars.iter().enumerate() {
        out.push(*ch);
        let Some(next) = chars.get(index + 1) else {
            continue;
        };
        let lower_or_digit = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        let split = (lower_or_digit && next.is_ascii_uppercase())
            || (ch.is_ascii_uppercase()
                && next.is_ascii_uppercase()
                && chars.get(index + 2).is_some_and(|c| c.is_ascii_lowercase()));
        if split {
            out.push(' ');
        }
    }
    out
}

/// Lowercase alphanumeric tokens (identifier boundaries split).
pub fn tokenize(text: &str) -> Vec<String> {
    split_identifiers(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(|token| token.to_ascii_lowercase())
        .collect()
}

/// Light, deterministic suffix stemmer (shorter stems for ASCII words).
pub fn stem(term: &str) -> String {
    if !term.is_ascii()
        || term.len() < 3
        || KEEP_AS_IS.contains(&term)
        || term.bytes().all(|byte| byte.is_ascii_digit())
    {
        return term.to_string();
    }
    if term.len() >= 5 && term.ends_with("ies") {
        return format!("{}y", &term[..term.len() - 3]);
    }
    const SUFFIXES: &[(&str, usize)] = &[
        ("ings", 6),
        ("ing", 5),
        ("edly", 6),
        ("ed", 4),
        ("ers", 5),
        ("er", 4),
        ("es", 4),
        ("s", 4),
        ("ly", 5),
    ];
    for (suffix, min_len) in SUFFIXES {
        if term.len() < *min_len || !term.ends_with(suffix) {
            continue;
        }
        let base = &term[..term.len() - suffix.len()];
        if base.len() < 3 {
            continue;
        }
        if *suffix == "es"
            && !["s", "x", "z", "ch", "sh"]
                .iter()
                .any(|ending| base.ends_with(ending))
        {
            continue;
        }
        return base.to_string();
    }
    term.to_string()
}

fn synonyms_of(term: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    for group in SYNONYM_GROUPS {
        if group.contains(&term) {
            for member in *group {
                if *member != term {
                    out.push(*member);
                }
            }
        }
    }
    out
}

fn group_canonical(term: &str) -> Option<&'static str> {
    for group in SYNONYM_GROUPS {
        if group.contains(&term) {
            return group.first().copied();
        }
    }
    None
}

fn forms_of(token: &str) -> Vec<String> {
    let stemmed = stem(token);
    let mut forms = vec![token.to_string(), stemmed.clone()];
    for synonym in synonyms_of(token).into_iter().chain(synonyms_of(&stemmed)) {
        forms.push(synonym.to_string());
        forms.push(stem(synonym));
    }
    let mut unique = Vec::new();
    for form in forms {
        if !unique.contains(&form) {
            unique.push(form);
        }
    }
    unique
}

/// Expanded index forms for stored/query text.
pub fn index_terms(text: &str) -> Vec<String> {
    let mut terms = Vec::new();
    for token in tokenize(text) {
        for form in forms_of(&token) {
            if !terms.contains(&form) {
                terms.push(form);
            }
        }
    }
    terms
}

pub(crate) fn query_groups(text: &str) -> Vec<QueryGroup> {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for token in tokenize(text) {
        if STOPWORDS.contains(&token.as_str()) {
            continue;
        }
        let stemmed = stem(&token);
        if STOPWORDS.contains(&stemmed.as_str()) {
            continue;
        }
        let key = group_canonical(&token)
            .or_else(|| group_canonical(&stemmed))
            .unwrap_or(stemmed.as_str())
            .to_string();
        let entry = groups.entry(key).or_default();
        for form in forms_of(&token) {
            if !entry.contains(&form) {
                entry.push(form);
            }
        }
    }
    groups
        .into_values()
        .map(|forms| QueryGroup { forms })
        .collect()
}

pub(crate) fn normalize_query(raw: &str) -> (String, bool) {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = collapsed.chars().count();
    if count > limits::MAX_QUERY_CHARS {
        let truncated: String = collapsed.chars().take(limits::MAX_QUERY_CHARS).collect();
        (truncated, true)
    } else {
        (collapsed, false)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Doc {
    pub(crate) token_forms: Vec<Vec<String>>,
    pub(crate) len: usize,
}

pub(crate) fn build_doc(record: &MemoryRecord) -> Doc {
    let mut combined = record.content.clone();
    if !record.tags.is_empty() {
        combined.push(' ');
        combined.push_str(&record.tags.join(" "));
    }
    let token_forms: Vec<Vec<String>> = tokenize(&combined)
        .into_iter()
        .map(|token| forms_of(&token))
        .collect();
    Doc {
        len: token_forms.len(),
        token_forms,
    }
}

pub(crate) fn tf(doc: &Doc, group: &QueryGroup) -> usize {
    doc.token_forms
        .iter()
        .filter(|forms| forms.iter().any(|form| group.forms.contains(form)))
        .count()
}

pub(crate) fn required_coverage(groups: usize) -> usize {
    if groups < 3 { 1 } else { 2 }
}

pub(crate) fn scope_weight(scope: &crate::MemoryScope) -> f64 {
    match scope {
        crate::MemoryScope::Global => 0.0,
        crate::MemoryScope::Workspace { .. } => 0.05,
        crate::MemoryScope::Repository { .. } => 0.1,
        crate::MemoryScope::Session { .. } => 0.15,
        crate::MemoryScope::Channel { .. } => 0.12,
    }
}

pub(crate) fn trust_weight(trust: TrustLevel) -> f64 {
    match trust {
        TrustLevel::Unverified => 0.0,
        TrustLevel::Trusted => 0.05,
        TrustLevel::Verified => 0.08,
        TrustLevel::System => 0.1,
    }
}
