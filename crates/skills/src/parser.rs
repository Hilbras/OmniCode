//! `SKILL.md` parser: YAML frontmatter + markdown body, usable as a function.
//!
//! Frontmatter is delimited by a leading `---` line and a closing `---`/`...`
//! line. Missing or invalid frontmatter fails closed.

use std::path::Path;

use crate::types::{Skill, SkillFrontmatter, SkillSource, flatten, normalize_name};
use crate::{MAX_DESCRIPTION_LEN, MAX_SKILL_BYTES, Result, SkillError};

/// Split `text` into (frontmatter YAML, body). Body is borrowed from `text`.
pub fn split_frontmatter(text: &str) -> Option<(String, &str)> {
    let bytes = text.as_bytes();
    let mut pos = 0usize;
    // Skip an optional BOM.
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        pos = 3;
    }
    // First line must be exactly `---`.
    let line_end = text[pos..].find('\n')? + pos;
    if text[pos..line_end].trim() != "---" {
        return None;
    }
    let fm_start = line_end + 1;
    let mut cursor = fm_start;
    while cursor <= text.len() {
        let next_end = text[cursor..]
            .find('\n')
            .map(|i| cursor + i)
            .unwrap_or(text.len());
        let line = &text[cursor..next_end];
        if line.trim() == "---" || line.trim() == "..." {
            let body_start = if next_end < text.len() {
                next_end + 1
            } else {
                text.len()
            };
            return Some((text[fm_start..cursor].to_string(), &text[body_start..]));
        }
        if next_end >= text.len() {
            break;
        }
        cursor = next_end + 1;
    }
    None
}

/// Parse a `SKILL.md` string. `dir_name` is the parent directory name (must
/// match `name` for directory skills).
pub fn parse_skill(text: &str, path: &Path, dir_name: &str, source: SkillSource) -> Result<Skill> {
    let path_str = path.display().to_string();
    if text.len() > MAX_SKILL_BYTES {
        return Err(SkillError::BodyTooLarge {
            path: path_str,
            len: text.len(),
            max: MAX_SKILL_BYTES,
        });
    }
    let (fm_text, body) =
        split_frontmatter(text).ok_or_else(|| SkillError::FrontmatterMissing(path_str.clone()))?;
    let fm: SkillFrontmatter = serde_yaml_ng::from_str(&fm_text)
        .map_err(|e| SkillError::FrontmatterInvalid(path_str.clone(), e.to_string()))?;
    finish(fm, body, path, dir_name, source)
}

/// Read and parse `<dir>/SKILL.md`.
pub fn parse_skill_dir(dir: &Path, source: SkillSource) -> Result<Skill> {
    let path = dir.join("SKILL.md");
    let text = std::fs::read_to_string(&path)?;
    let dir_name = dir
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    parse_skill(&text, &path, &dir_name, source)
}

fn finish(
    fm: SkillFrontmatter,
    body: &str,
    path: &Path,
    dir_name: &str,
    source: SkillSource,
) -> Result<Skill> {
    let path_str = path.display().to_string();
    let name = if fm.name.trim().is_empty() {
        if dir_name.is_empty() {
            return Err(SkillError::FrontmatterInvalid(
                path_str,
                "missing name".into(),
            ));
        }
        normalize_name(dir_name)
    } else {
        normalize_name(&fm.name)
    };
    if !dir_name.is_empty() && name != normalize_name(dir_name) {
        return Err(SkillError::NameMismatch {
            path: path_str,
            found: fm.name.clone(),
            expected: dir_name.to_string(),
        });
    }
    let description = flatten(&fm.description);
    if description.is_empty() {
        return Err(SkillError::FrontmatterInvalid(
            path_str,
            "missing description".into(),
        ));
    }
    if description.chars().count() > MAX_DESCRIPTION_LEN {
        return Err(SkillError::DescriptionTooLong {
            path: path_str,
            len: description.chars().count(),
            max: MAX_DESCRIPTION_LEN,
        });
    }
    let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    Ok(Skill {
        name,
        description,
        when_to_use: fm.when_to_use.map(|w| flatten(&w)),
        body: body.trim().to_string(),
        path: path.to_path_buf(),
        dir,
        source,
        trust: source.trust(),
        allowed_tools: fm.allowed_tools.map(|t| t.to_vec()).unwrap_or_default(),
        disallowed_tools: fm.disallowed_tools.map(|t| t.to_vec()).unwrap_or_default(),
        disable_model_invocation: fm.disable_model_invocation,
        argument_hint: fm.argument_hint,
        version: fm.version,
        extra: fm.extra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn path() -> PathBuf {
        PathBuf::from("/tmp/demo/SKILL.md")
    }

    #[test]
    fn splits_and_parses_fields() {
        let text = "---\nname: demo\ndescription: \"A demo skill\"\nwhen-to-use: when testing\nallowed-tools: Read, Grep\ndisable-model-invocation: true\n---\n# Body\nHello\n";
        let s = parse_skill(text, &path(), "demo", SkillSource::User).unwrap();
        assert_eq!(s.name, "demo");
        assert_eq!(s.description, "A demo skill");
        assert_eq!(s.when_to_use.as_deref(), Some("when testing"));
        assert_eq!(s.allowed_tools, vec!["Read", "Grep"]);
        assert!(s.disable_model_invocation);
        assert_eq!(s.body, "# Body\nHello");
        assert_eq!(s.trust, crate::Trust::Trusted);
        assert!(s.safe_to_auto_load());
    }

    #[test]
    fn rejects_missing_frontmatter_and_name_mismatch() {
        assert!(matches!(
            parse_skill("# no frontmatter", &path(), "demo", SkillSource::User),
            Err(SkillError::FrontmatterMissing(_))
        ));
        let text = "---\nname: other\ndescription: d\n---\nbody";
        assert!(matches!(
            parse_skill(text, &path(), "demo", SkillSource::Project),
            Err(SkillError::NameMismatch { .. })
        ));
    }

    #[test]
    fn rejects_long_description_and_body() {
        let long = "x".repeat(MAX_DESCRIPTION_LEN + 1);
        let text = format!("---\nname: demo\ndescription: {long}\n---\nbody");
        assert!(matches!(
            parse_skill(&text, &path(), "demo", SkillSource::User),
            Err(SkillError::DescriptionTooLong { .. })
        ));
        let big = format!(
            "---\nname: demo\ndescription: d\n---\n{}",
            "y".repeat(MAX_SKILL_BYTES + 1)
        );
        assert!(matches!(
            parse_skill(&big, &path(), "demo", SkillSource::User),
            Err(SkillError::BodyTooLarge { .. })
        ));
    }

    #[test]
    fn untrusted_sources_and_unknown_keys_gate_auto_load() {
        let text = "---\nname: demo\ndescription: d\nod: executable\n---\nbody";
        let s = parse_skill(text, &path(), "demo", SkillSource::Project).unwrap();
        assert_eq!(s.trust, crate::Trust::Untrusted);
        assert!(!s.safe_to_auto_load());
        assert!(s.extra.contains_key("od"));
    }
}
