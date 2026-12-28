//! Discovery: scan roots for `*/SKILL.md`, resolve name clashes.
//!
//! Rules (from the study):
//! - same name, strictly higher priority root wins, loser recorded as `shadowed`;
//! - same name, same priority, identical body/description is deduped;
//! - same name, same priority, different content → ambiguous (refused);
//! - symlinks must resolve inside their root (no escapes).
//! - hidden dirs, `node_modules`, `.git`, and support dirs are skipped.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::parser::parse_skill_dir;
use crate::roots::SkillRoot;
use crate::types::Skill;
use crate::{Result, SkillError};

/// Outcome of discovery across all roots.
#[derive(Debug, Default)]
pub struct Discovered {
    pub skills: Vec<Skill>,
    pub shadowed: Vec<Skill>,
    pub ambiguous: Vec<(String, Vec<PathBuf>)>,
    pub skipped: Vec<(PathBuf, String)>,
}

impl Discovered {
    pub fn get(&self, name: &str) -> Option<&Skill> {
        let n = crate::normalize_name(name);
        self.skills.iter().find(|s| s.name == n)
    }
}

/// Discover skills in `roots`, scanning the top two levels for `SKILL.md`.
pub fn discover(roots: &[SkillRoot]) -> Result<Discovered> {
    let mut ordered: Vec<&SkillRoot> = roots.iter().collect();
    ordered.sort_by_key(|r| std::cmp::Reverse(r.priority));

    let mut by_name: HashMap<String, Vec<Skill>> = HashMap::new();
    let mut skipped = Vec::new();
    for root in ordered {
        if !root.path.is_dir() {
            continue;
        }
        let real_root = fs::canonicalize(&root.path).unwrap_or_else(|_| root.path.clone());
        for entry in fs::read_dir(&root.path)? {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    skipped.push((root.path.clone(), e.to_string()));
                    continue;
                }
            };
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if is_skipped_dir(&name) {
                continue;
            }
            let skill_md = path.join("SKILL.md");
            if !skill_md.is_file() {
                continue;
            }
            // Symlink escape check: real path must stay under the root.
            let real = match fs::canonicalize(&skill_md) {
                Ok(p) => p,
                Err(e) => {
                    skipped.push((skill_md, e.to_string()));
                    continue;
                }
            };
            if !real.starts_with(&real_root) {
                skipped.push((skill_md, "symlink escapes root".into()));
                continue;
            }
            match parse_skill_dir(&path, root.source) {
                Ok(mut skill) => {
                    skill.source = root.source;
                    skill.trust = root.source.trust();
                    by_name.entry(skill.name.clone()).or_default().push(skill);
                }
                Err(e) => skipped.push((skill_md, e.to_string())),
            }
        }
    }

    let mut out = Discovered {
        skipped,
        ..Default::default()
    };
    let mut names: Vec<String> = by_name.keys().cloned().collect();
    names.sort();
    for name in names {
        let mut candidates = by_name.remove(&name).unwrap_or_default();
        // Highest priority first (stable: roots were scanned in priority order).
        let mut winner = candidates.remove(0);
        let mut same_priority_conflict = Vec::new();
        for c in candidates {
            if c.description == winner.description && c.body == winner.body {
                out.shadowed.push(c); // identical duplicate
            } else if priority_equal(roots, &winner, &c) {
                same_priority_conflict.push(c);
            } else {
                out.shadowed.push(c);
            }
        }
        if !same_priority_conflict.is_empty() {
            let mut paths = vec![winner.path.clone()];
            paths.extend(same_priority_conflict.iter().map(|c| c.path.clone()));
            out.ambiguous.push((name, paths));
            continue;
        }
        let _ = &mut winner;
        out.skills.push(winner);
    }
    Ok(out)
}

fn priority_equal(roots: &[SkillRoot], a: &Skill, b: &Skill) -> bool {
    let pa = roots
        .iter()
        .find(|r| a.path.starts_with(&r.path))
        .map(|r| r.priority)
        .unwrap_or(0);
    let pb = roots
        .iter()
        .find(|r| b.path.starts_with(&r.path))
        .map(|r| r.priority)
        .unwrap_or(0);
    pa == pb
}

fn is_skipped_dir(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name,
            "node_modules" | "__pycache__" | "scripts" | "agents" | "references"
        )
}

/// Build a catalog from discovered skills.
pub fn catalog_from(roots: &[SkillRoot]) -> Result<crate::Catalog> {
    let found = discover(roots)?;
    Ok(crate::Catalog::new(found.skills))
}

/// Convenience: parse a single skill file (for tests and the Skill tool).
pub fn load_one(path: &Path, source: crate::SkillSource) -> Result<Skill> {
    let dir = path
        .parent()
        .ok_or_else(|| SkillError::FrontmatterMissing(path.display().to_string()))?;
    parse_skill_dir(dir, source)
}
