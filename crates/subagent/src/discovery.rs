//! Agent profile discovery with scoped precedence and builtin override rules
//! (spec 0019a).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::agent_file::parse_agent_file;
use crate::builtins::builtin_profiles;
use crate::profile::{AgentProfile, AgentSource};

/// Discovery inputs. Typical construction: `DiscoveryOptions::new(cwd, home)`.
#[derive(Debug, Clone)]
pub struct DiscoveryOptions {
    pub cwd: PathBuf,
    /// OmniCode home (`$OMNICODE_HOME`): user agents live in `<home>/agents`.
    pub home: PathBuf,
    /// OS user home for `~/.agents/agents` (defaults to `home`).
    pub user_home: PathBuf,
    pub extra_dirs: Vec<PathBuf>,
    pub explicit_files: Vec<PathBuf>,
    /// Plugin agent directories (each scanned recursively; scope `plugin`).
    pub plugin_dirs: Vec<(String, PathBuf)>,
}

impl DiscoveryOptions {
    pub fn new(cwd: impl Into<PathBuf>, home: impl Into<PathBuf>) -> Self {
        let home = home.into();
        let user_home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.clone());
        Self {
            cwd: cwd.into(),
            home,
            user_home,
            extra_dirs: Vec::new(),
            explicit_files: Vec::new(),
            plugin_dirs: Vec::new(),
        }
    }

    pub fn with_user_home(mut self, user_home: impl Into<PathBuf>) -> Self {
        self.user_home = user_home.into();
        self
    }

    pub fn with_extra_dirs(mut self, dirs: impl IntoIterator<Item = PathBuf>) -> Self {
        self.extra_dirs = dirs.into_iter().collect();
        self
    }

    pub fn with_explicit_files(mut self, files: impl IntoIterator<Item = PathBuf>) -> Self {
        self.explicit_files = files.into_iter().collect();
        self
    }

    pub fn with_plugin_dirs(mut self, dirs: impl IntoIterator<Item = (String, PathBuf)>) -> Self {
        self.plugin_dirs = dirs.into_iter().collect();
        self
    }
}

/// Effective profiles by name plus non-fatal discovery warnings.
#[derive(Debug, Clone, Default)]
pub struct AgentDiscovery {
    pub profiles: BTreeMap<String, AgentProfile>,
    pub warnings: Vec<String>,
}

impl AgentDiscovery {
    pub fn get(&self, name: &str) -> Option<&AgentProfile> {
        self.profiles.get(name)
    }

    pub fn list(&self) -> Vec<&AgentProfile> {
        self.profiles.values().collect()
    }

    pub fn names(&self) -> Vec<&str> {
        self.profiles.keys().map(String::as_str).collect()
    }

    pub fn len(&self) -> usize {
        self.profiles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }
}

/// Discover effective profiles: explicit > project > extra > user > plugin >
/// builtin. Higher scopes win on name clashes; replacing a builtin requires
/// `override: true` (or an explicit `--agent-file`). Invalid files are skipped
/// with warnings; invalid explicit files are fatal.
pub fn discover(options: &DiscoveryOptions) -> Result<AgentDiscovery, String> {
    let mut warnings = Vec::new();
    let mut profiles: BTreeMap<String, AgentProfile> = builtin_profiles()
        .into_iter()
        .map(|profile| (profile.name.clone(), profile))
        .collect();

    // Process explicit first (strict), then project/extra/user/plugin with the
    // source assigned per file path.
    let explicit_files: Vec<PathBuf> = options.explicit_files.clone();
    for path in &explicit_files {
        let profile = crate::agent_file::load_explicit_agent(path)
            .map_err(|e| format!("invalid agent file {}: {e}", path.display()))?;
        merge_profile(&mut profiles, profile, &mut warnings);
    }
    let project_files = project_files(&options.cwd);
    let mut ordered: Vec<(AgentSource, PathBuf)> = Vec::new();
    for path in project_files {
        ordered.push((AgentSource::Project { path: path.clone() }, path));
    }
    for path in scan_dirs(&options.extra_dirs) {
        ordered.push((AgentSource::Extra { path: path.clone() }, path));
    }
    for path in scan_dirs(&user_dirs(options)) {
        ordered.push((AgentSource::User { path: path.clone() }, path));
    }
    for (id, dir) in &options.plugin_dirs {
        for path in scan_dir(dir) {
            ordered.push((AgentSource::Plugin { id: id.clone() }, path));
        }
    }
    for (source, path) in ordered {
        match parse_agent_file(&path, source) {
            Ok(profile) => merge_profile(&mut profiles, profile, &mut warnings),
            Err(e) => warnings.push(format!("skipped agent file {}: {e}", path.display())),
        }
    }

    Ok(AgentDiscovery { profiles, warnings })
}

fn merge_profile(
    profiles: &mut BTreeMap<String, AgentProfile>,
    profile: AgentProfile,
    warnings: &mut Vec<String>,
) {
    let name = profile.name.clone();
    if let Some(existing) = profiles.get(&name) {
        if existing.is_builtin {
            let explicit = matches!(profile.source, AgentSource::Explicit { .. });
            if profile.override_builtin || explicit {
                profiles.insert(name, profile);
            } else {
                warnings.push(format!(
                    "agent '{name}' from {} requires override: true to replace the builtin",
                    profile.source.label()
                ));
            }
        }
        // Existing non-builtin profile is from a higher or equal scope: wins.
        return;
    }
    profiles.insert(name, profile);
}

fn user_dirs(options: &DiscoveryOptions) -> Vec<PathBuf> {
    let mut dirs = vec![options.home.join("agents")];
    let legacy = options.user_home.join(".agents").join("agents");
    if legacy != dirs[0] {
        dirs.push(legacy);
    }
    dirs
}

fn project_dirs(cwd: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut cursor = cwd.to_path_buf();
    for _ in 0..64 {
        for relative in [".omnicode/agents", ".agents/agents"] {
            let dir = cursor.join(relative);
            if dir.is_dir() {
                dirs.push(dir);
            }
        }
        if cursor.join(".git").exists() {
            break;
        }
        let Some(parent) = cursor.parent() else {
            break;
        };
        cursor = parent.to_path_buf();
    }
    dirs
}

fn project_files(cwd: &Path) -> Vec<PathBuf> {
    project_dirs(cwd)
        .iter()
        .flat_map(|dir| scan_dir(dir))
        .collect()
}

fn scan_dirs(dirs: &[PathBuf]) -> Vec<PathBuf> {
    dirs.iter().flat_map(|dir| scan_dir(dir)).collect()
}

/// Recursively collect `.md` files in a directory, sorted by path.
pub fn scan_dir(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_recursive(dir, &mut out);
    out.sort();
    out
}

fn collect_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.path());
    for entry in entries {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_recursive(&path, out);
        } else if file_type.is_file() && path.extension().and_then(|e| e.to_str()) == Some("md") {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn precedence_and_override_rules() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().join("repo");
        let sub = cwd.join("src").join("deep");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(cwd.join(".git")).unwrap();
        let home = dir.path().join("home");
        let user_home = dir.path().join("userhome");
        let extra = dir.path().join("extra");
        let plugin = dir.path().join("plugin");
        write(
            &cwd.join(".omnicode/agents/shared.md"),
            "---\ndescription: project shared\n---\nproject body",
        );
        write(
            &extra.join("shared.md"),
            "---\ndescription: extra shared\n---\nextra body",
        );
        write(
            &home.join("agents/shared.md"),
            "---\ndescription: user shared\n---\nuser body",
        );
        write(
            &plugin.join("shared.md"),
            "---\ndescription: plugin shared\n---\nplugin body",
        );
        write(
            &sub.join(".agents/agents/nested.md"),
            "---\ndescription: nested project\n---\nnested body",
        );
        write(
            &cwd.join(".omnicode/agents/coder.md"),
            "---\ndescription: bad override\n---\nno override",
        );
        write(
            &cwd.join(".omnicode/agents/explore.md"),
            "---\ndescription: custom explore\noverride: true\n---\ncustom explore",
        );
        write(&home.join("agents/broken.md"), "no frontmatter");
        let explicit = dir.path().join("explicit.md");
        write(
            &explicit,
            "---\nname: shared\ndescription: explicit shared\n---\nexplicit body",
        );
        let opts = DiscoveryOptions::new(&sub, &home)
            .with_user_home(&user_home)
            .with_extra_dirs([extra])
            .with_plugin_dirs([("p".to_string(), plugin)])
            .with_explicit_files([explicit]);
        let found = discover(&opts).unwrap();
        assert_eq!(found.get("shared").unwrap().description, "explicit shared");
        assert_eq!(
            found.get("shared").unwrap().source,
            AgentSource::Explicit {
                path: dir.path().join("explicit.md")
            }
        );
        assert_eq!(found.get("nested").unwrap().description, "nested project");
        // Builtin override requires override: true.
        assert_eq!(found.get("coder").unwrap().source, AgentSource::Builtin);
        assert!(
            found
                .warnings
                .iter()
                .any(|w| w.contains("requires override: true"))
        );
        let explore = found.get("explore").unwrap();
        assert!(!explore.is_builtin);
        assert_eq!(explore.description, "custom explore");
        // Invalid user file is skipped with a warning.
        assert!(
            found
                .warnings
                .iter()
                .any(|w| w.contains("skipped agent file"))
        );
        // Builtins still present.
        assert!(found.get("plan").unwrap().is_builtin);
    }

    #[test]
    fn without_explicit_project_beats_extra_and_builtin_override_works() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().join("repo");
        std::fs::create_dir_all(cwd.join(".git")).unwrap();
        let home = dir.path().join("home");
        let extra = dir.path().join("extra");
        write(
            &cwd.join(".omnicode/agents/shared.md"),
            "---\ndescription: project\n---\nproject",
        );
        write(
            &extra.join("shared.md"),
            "---\ndescription: extra\n---\nextra",
        );
        write(
            &cwd.join(".omnicode/agents/plan.md"),
            "---\ndescription: my plan\noverride: true\ntools: Read\n---\nmy plan body",
        );
        let opts = DiscoveryOptions::new(&cwd, &home)
            .with_user_home(home.join("nouser"))
            .with_extra_dirs([extra]);
        let found = discover(&opts).unwrap();
        assert_eq!(found.get("shared").unwrap().description, "project");
        let plan = found.get("plan").unwrap();
        assert_eq!(plan.description, "my plan");
        assert!(plan.tool_allowed("Read"));
        assert!(!plan.tool_allowed("Grep"));
    }

    #[test]
    fn strict_explicit_invalid_file_errors() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let bad = dir.path().join("bad.md");
        write(&bad, "---\nname: Bad Name\ndescription: x\n---\nb");
        let opts = DiscoveryOptions::new(dir.path(), &home)
            .with_user_home(home.join("nouser"))
            .with_explicit_files([bad]);
        let err = discover(&opts).unwrap_err();
        assert!(err.contains("invalid agent file"), "{err}");
    }
}
