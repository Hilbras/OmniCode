//! Skill roots: user → project (walk up to `.git`) → plugins → builtin.

use std::path::{Path, PathBuf};

use crate::types::SkillSource;

/// A directory scanned for skill subdirectories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillRoot {
    pub path: PathBuf,
    pub source: SkillSource,
    pub priority: u32,
}

impl SkillRoot {
    pub fn new(path: impl Into<PathBuf>, source: SkillSource, priority: u32) -> Self {
        Self {
            path: path.into(),
            source,
            priority,
        }
    }
}

/// Whether the generic user skills root (`~/.agents/skills`) is enabled
/// (old `OMNICODE_USER_GENERIC_SKILLS=false` disables it).
fn generic_user_skills_enabled() -> bool {
    match std::env::var("OMNICODE_USER_GENERIC_SKILLS") {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        ),
        Err(_) => true,
    }
}

/// User-level roots: `<home>/skills` (the OmniCode home is already
/// `~/.omnicode`, so this is `~/.omnicode/skills`) then the generic
/// `~/.agents/skills` (sibling of the OmniCode home directory).
pub fn user_roots(home: &Path) -> Vec<SkillRoot> {
    let mut out = vec![SkillRoot::new(home.join("skills"), SkillSource::User, 100)];
    if generic_user_skills_enabled()
        && let Some(os_home) = home.parent()
    {
        out.push(SkillRoot::new(
            os_home.join(".agents").join("skills"),
            SkillSource::User,
            90,
        ));
    }
    out
}

/// Project roots: walk from `cwd` up to (and including) the dir containing
/// `.git`; `.omnicode/skills` beats `.agents/skills` at each level.
pub fn project_roots(cwd: &Path) -> Vec<SkillRoot> {
    let mut out = Vec::new();
    let mut priority = 200u32;
    let mut dir = Some(cwd.to_path_buf());
    let mut anchored = false;
    while let Some(current) = dir {
        out.push(SkillRoot::new(
            current.join(".omnicode").join("skills"),
            SkillSource::Project,
            priority,
        ));
        out.push(SkillRoot::new(
            current.join(".agents").join("skills"),
            SkillSource::Project,
            priority.saturating_sub(1),
        ));
        priority = priority.saturating_sub(10);
        if current.join(".git").exists() {
            anchored = true;
            break;
        }
        dir = current.parent().map(|p| p.to_path_buf());
    }
    if !anchored {
        // No git marker anywhere on the chain: only the workspace itself is a
        // project root, never shared parents such as /tmp or /.
        out.truncate(2.min(out.len()));
    }
    out
}

/// Configured extra roots (highest priority) + project + user. Project roots
/// (`.omnicode/skills`, `.agents/skills`) are included only when the workspace
/// is trusted (`include_project`); an untrusted folder activates nothing.
pub fn roots_for(
    home: &Path,
    cwd: &Path,
    extra: &[(PathBuf, SkillSource)],
    include_project: bool,
) -> Vec<SkillRoot> {
    let mut out: Vec<SkillRoot> = extra
        .iter()
        .enumerate()
        .map(|(i, (p, src))| SkillRoot::new(p.clone(), *src, 300 + i as u32))
        .collect();
    if include_project {
        out.extend(project_roots(cwd));
    }
    out.extend(user_roots(home));
    out
}

/// Configured extra roots (highest priority) + user + project + plugin + builtin.
pub fn default_roots(home: &Path, cwd: &Path, extra: &[(PathBuf, SkillSource)]) -> Vec<SkillRoot> {
    roots_for(home, cwd, extra, true)
}

/// Roots declared by a plugin directory (`<plugin>/.omnicode-plugin/plugin.json`
/// style manifests list skill dirs; here we accept an explicit dir).
pub fn plugin_root(dir: impl Into<PathBuf>, priority: u32) -> SkillRoot {
    SkillRoot::new(dir, SkillSource::Plugin, priority)
}

/// Path eaten by `SkillRoot.priority` ordering: higher wins.
pub fn sort_roots(roots: &mut [SkillRoot]) {
    roots.sort_by_key(|r| std::cmp::Reverse(r.priority));
}
