//! Memory capture helpers (spec 0022b): agent saves, user-stated preferences,
//! file evidence and compaction task-state capture. Deterministic, no model
//! calls.

use std::path::Path;

use crate::MemoryError;
use crate::consolidate::normalize_for_fingerprint;
use crate::continuity::{SessionContinuityState, capture_session_continuity};
use crate::model::{MemoryDraft, MemoryEvidence, MemoryRecord, MemoryStatus, Provenance};
use crate::retrieve::RetrievalResult;
use crate::scope::MemoryScope;
use crate::store::MemoryStore;
use crate::trust::evidence_for_file;

/// Collect verifiable evidence citations for readable files under `root`
/// (absolute paths are read as-is; missing/unreadable files are skipped).
pub fn collect_file_evidence(
    root: &Path,
    paths: &[String],
    captured_at: i64,
) -> Vec<MemoryEvidence> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for raw in paths {
        let path = raw.trim();
        if path.is_empty() {
            continue;
        }
        let candidate = Path::new(path);
        let full = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            root.join(candidate)
        };
        if seen
            .iter()
            .any(|existing: &std::path::PathBuf| existing == &full)
        {
            continue;
        }
        seen.push(full.clone());
        if let Ok(bytes) = std::fs::read(full) {
            out.push(evidence_for_file(path, &bytes, captured_at));
        }
    }
    out
}

/// Agent-authored save: always `unverified` and cannot set trust, legal hold
/// or sensitivity (agent saves use normal sensitivity).
pub fn capture_agent(
    store: &mut MemoryStore,
    content: &str,
    scope: MemoryScope,
    tags: Vec<String>,
    evidence: Vec<MemoryEvidence>,
    now: i64,
) -> Result<MemoryRecord, MemoryError> {
    let draft = MemoryDraft::new(content, scope, Provenance::Agent)
        .with_tags(tags)
        .with_evidence(evidence);
    store.create(draft, now)
}

/// Parse the compaction handoff summary headings (`## Objective`,
/// `## Decisions`, `## Work State` subheadings, `## Next Move`,
/// `## Relevant Files`). Returns `None` when no task state is present.
pub fn parse_compaction_summary(summary: &str) -> Option<SessionContinuityState> {
    let mut state = SessionContinuityState::default();
    let mut objective_items: Vec<String> = Vec::new();
    let mut heading = String::new();
    let mut subheading = String::new();
    for raw in summary.lines() {
        let line = raw.trim_end();
        if let Some(text) = line.strip_prefix("### ") {
            subheading = text.trim().to_ascii_lowercase();
            continue;
        }
        if let Some(text) = line.strip_prefix("## ") {
            heading = text.trim().to_ascii_lowercase();
            subheading.clear();
            continue;
        }
        if heading.is_empty() {
            continue;
        }
        let Some(item) = bullet_text(line) else {
            continue;
        };
        match heading.as_str() {
            "objective" => objective_items.push(item),
            "decisions" => state.decisions.push(item),
            "next move" | "next steps" => state.next_steps.push(item),
            "relevant files" => {
                if let Some(reference) = file_ref_from(&item) {
                    state.file_refs.push(reference);
                }
            }
            "work state" => match subheading.as_str() {
                "completed" => state.completed.push(item),
                "active" | "in progress" => state.active.push(item),
                "blocked" | "blockers" => state.blockers.push(item),
                _ => {}
            },
            _ => {}
        }
    }
    if !objective_items.is_empty() {
        state.objective = objective_items.join(" ");
    }
    if state.is_empty() {
        return None;
    }
    if state.objective.trim().is_empty() {
        state.objective = "Task state captured at compaction".to_string();
    }
    Some(state)
}

fn bullet_text(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let body = if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))
    {
        rest
    } else {
        let digits_end = trimmed
            .char_indices()
            .take_while(|(_, ch)| ch.is_ascii_digit())
            .map(|(index, ch)| index + ch.len_utf8())
            .last()?;
        trimmed[digits_end..].strip_prefix(". ")?
    };
    let body = body.trim();
    if body.is_empty() || body.eq_ignore_ascii_case("(none)") {
        return None;
    }
    Some(body.to_string())
}

fn file_ref_from(item: &str) -> Option<String> {
    if let Some(start) = item.find('`')
        && let Some(end) = item[start + 1..].find('`')
    {
        let reference = item[start + 1..start + 1 + end].trim();
        if !reference.is_empty() {
            return Some(reference.to_string());
        }
    }
    let colon = item.find(':')?;
    if colon == 0 {
        return None;
    }
    let candidate = item[..colon].trim();
    (!candidate.is_empty()).then(|| candidate.to_string())
}

/// Capture task state from a compaction summary into a session-scoped
/// continuity record, citing readable files from `## Relevant Files`.
pub fn capture_compaction_task_state(
    store: &mut MemoryStore,
    session_id: &str,
    summary: &str,
    root: &Path,
    now: i64,
) -> Result<Option<MemoryRecord>, MemoryError> {
    let Some(state) = parse_compaction_summary(summary) else {
        return Ok(None);
    };
    let evidence = collect_file_evidence(root, &state.file_refs, now);
    capture_session_continuity(store, session_id, &state, evidence, now).map(Some)
}

fn clause_split(text: &str) -> Vec<(String, bool)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut current = String::new();
    for (index, ch) in chars.iter().enumerate() {
        match ch {
            '\n' | ';' => {
                push_clause(&mut out, &current, false);
                current.clear();
            }
            '.' | '!' | '?' => {
                let next = chars.get(index + 1).copied();
                if next.is_none() || next.is_some_and(char::is_whitespace) {
                    push_clause(&mut out, &current, *ch == '?');
                    current.clear();
                } else {
                    current.push(*ch);
                }
            }
            _ => current.push(*ch),
        }
    }
    push_clause(&mut out, &current, false);
    out
}

fn push_clause(out: &mut Vec<(String, bool)>, current: &str, question: bool) {
    let clause = current.split_whitespace().collect::<Vec<_>>().join(" ");
    if !clause.is_empty() {
        out.push((clause, question));
    }
}

fn is_preference_clause(clause: &str) -> bool {
    let lower = clause.to_ascii_lowercase();
    const CUES: &[&str] = &[
        "i prefer ",
        "i like ",
        "i always use ",
        "i always want ",
        "i want ",
        "from now on",
        "going forward",
        "i don't like ",
        "i do not like ",
        "i don't want ",
        "i do not want ",
        "always ",
        "never ",
    ];
    CUES.iter().any(|cue| lower.starts_with(cue))
}

/// Deterministic user-preference extraction from user prompts; returns the
/// original clauses (including negation) in order, case-insensitively unique.
pub fn extract_preferences(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for (clause, question) in clause_split(text) {
        if question || !is_preference_clause(&clause) {
            continue;
        }
        let key = clause.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(clause);
    }
    out
}

/// Capture user-stated preferences as `user` provenance (`trusted`) with the
/// `preference` tag, skipping active duplicates in the same scope.
pub fn capture_user_preferences(
    store: &mut MemoryStore,
    text: &str,
    scope: MemoryScope,
    now: i64,
) -> Result<Vec<MemoryRecord>, MemoryError> {
    let scope_key = scope.key()?;
    let mut existing: Vec<String> = store
        .list()?
        .into_iter()
        .filter(|record| record.status == MemoryStatus::Active && record.scope_key == scope_key)
        .map(|record| normalize_for_fingerprint(&record.content))
        .collect();
    let mut created = Vec::new();
    for preference in extract_preferences(text) {
        let normalized = normalize_for_fingerprint(&preference);
        if existing.contains(&normalized) {
            continue;
        }
        let draft = MemoryDraft::new(preference, scope.clone(), Provenance::User)
            .with_tags(vec!["preference".to_string()]);
        let record = store.create(draft, now)?;
        existing.push(normalized);
        created.push(record);
    }
    Ok(created)
}

/// Mark retrieved records as used (`last_used_at`) for usage tracking.
pub fn note_access(
    store: &mut MemoryStore,
    result: &RetrievalResult,
    now: i64,
) -> Result<usize, MemoryError> {
    let mut count = 0usize;
    for item in &result.results {
        store.mark_used(&item.record.id, now)?;
        count += 1;
    }
    Ok(count)
}
