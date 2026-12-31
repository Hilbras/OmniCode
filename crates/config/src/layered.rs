//! Layered config loading for hosts: the user's `config.toml` merged with an
//! optional managed document. A section the managed document sets replaces
//! the user's wholesale and its policy statements rank above every other
//! layer, so a managed tier is enforced by every host that loads through this
//! module — not just displayed.

use std::path::{Path, PathBuf};

use crate::{Config, ConfigError};

/// Environment variable naming the managed config document explicitly.
pub const MANAGED_CONFIG_ENV: &str = "OMNICODE_MANAGED_CONFIG";
/// System-wide managed document (Unix); absent elsewhere unless the variable
/// above names one.
pub const DEFAULT_MANAGED_CONFIG: &str = "/etc/omnicode/config.toml";

/// A loaded managed document.
#[derive(Debug, Clone)]
pub struct Managed {
    pub path: PathBuf,
    pub config: Config,
    /// Top-level sections the document mentions (locked), in document order.
    pub sections: Vec<String>,
}

/// The user document, the optional managed document and their merge.
#[derive(Debug, Clone)]
pub struct Layered {
    /// `<home>/config.toml` (defaults when the file is absent).
    pub user: Config,
    /// The managed document, when one exists.
    pub managed: Option<Managed>,
    /// What hosts run with: `merge(&[(Global, user), (Managed, managed)])`.
    pub effective: Config,
    user_present: bool,
}

impl Layered {
    /// Whether `<home>/config.toml` exists.
    pub fn user_present(&self) -> bool {
        self.user_present
    }

    /// Top-level sections the managed document mentions.
    pub fn managed_sections(&self) -> Vec<String> {
        self.managed
            .as_ref()
            .map(|managed| managed.sections.clone())
            .unwrap_or_default()
    }

    /// Whether a top-level section is locked by the managed document.
    pub fn is_managed(&self, section: &str) -> bool {
        self.managed_sections().iter().any(|name| name == section)
    }
}

/// Resolve the managed document path from `OMNICODE_MANAGED_CONFIG` (when it
/// names an existing file), else the system default when present.
pub(crate) fn managed_path(env_value: Option<&str>) -> Option<PathBuf> {
    if let Some(raw) = env_value.map(str::trim).filter(|raw| !raw.is_empty()) {
        let path = PathBuf::from(raw);
        return path.is_file().then_some(path);
    }
    let default = Path::new(DEFAULT_MANAGED_CONFIG);
    default.is_file().then(|| default.to_path_buf())
}

/// The managed document path in effect for this process.
pub fn managed_config_path() -> Option<PathBuf> {
    managed_path(std::env::var(MANAGED_CONFIG_ENV).ok().as_deref())
}

/// Load the user document under `home` with an explicit managed document
/// (hosts with their own discovery, tests).
/// The effective config: the user document with every section the managed
/// document mentions replaced wholesale; managed policy statements append
/// after the user's so they win on overlap.
fn effective_from(user: &Config, managed: &Managed) -> Config {
    let mut out = user.clone();
    let (Ok(mut base), Ok(managed_value)) = (
        serde_json::to_value(user),
        serde_json::to_value(&managed.config),
    ) else {
        return out;
    };
    let (Some(base), Some(managed_map)) = (base.as_object_mut(), managed_value.as_object()) else {
        return out;
    };
    for section in &managed.sections {
        if section == "policy" {
            continue;
        }
        if let Some(value) = managed_map.get(section) {
            base.insert(section.clone(), value.clone());
        }
    }
    if let Ok(config) = serde_json::from_value::<Config>(serde_json::Value::Object(base.clone())) {
        out = config;
    }
    if managed.sections.iter().any(|section| section == "policy") {
        let mut statements = user.policy_statements();
        statements.extend(managed.config.policy_statements());
        out.policy.statements = statements;
    }
    out
}

pub fn load_with(home: &Path, managed: Option<PathBuf>) -> Result<Layered, ConfigError> {
    let user_path = home.join("config.toml");
    let user_present = user_path.exists();
    let user = crate::read_file(&user_path)?.unwrap_or_default();
    let managed = match managed {
        Some(path) => {
            let text =
                std::fs::read_to_string(&path).map_err(|e| ConfigError::Io(e.to_string()))?;
            let config = crate::parse_toml(&text)?;
            let table: toml::Table =
                toml::from_str(&text).map_err(|e| ConfigError::Parse(e.to_string()))?;
            Some(Managed {
                path,
                config,
                sections: table.keys().cloned().collect(),
            })
        }
        None => None,
    };
    let effective = match &managed {
        Some(managed) => effective_from(&user, managed),
        None => user.clone(),
    };
    Ok(Layered {
        user,
        managed,
        effective,
        user_present,
    })
}

/// Load the user document under `home` and the managed document in effect.
pub fn load(home: &Path) -> Result<Layered, ConfigError> {
    load_with(home, managed_config_path())
}

/// Effective config for `home`; `None` when no document exists. A drop-in for
/// `read_file(&home.join("config.toml"))` that honours the managed tier.
pub fn read_layered(home: &Path) -> Result<Option<Config>, ConfigError> {
    let layered = load(home)?;
    Ok((layered.user_present || layered.managed.is_some()).then_some(layered.effective))
}

/// Write a TOML document atomically (temp file + rename) with owner-only
/// permissions, creating parent directories.
pub fn write_toml_atomic(path: &Path, text: &str) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| ConfigError::Io(e.to_string()))?;
    }
    let tmp = path.with_extension(format!("toml.tmp-{}", std::process::id()));
    let write = || -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.create(true).truncate(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        std::io::Write::write_all(&mut file, text.as_bytes())?;
        file.sync_all()
    };
    write().map_err(|e| ConfigError::Io(format!("{}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, path).map_err(|e| ConfigError::Io(format!("{}: {e}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> tempfile::TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    #[test]
    fn managed_document_replaces_sections_wholesale_and_is_reported() {
        let home = home();
        std::fs::write(
            home.path().join("config.toml"),
            "[model]\nmodel = \"user-model\"\n\n[permissions]\nmode = \"yolo\"\n",
        )
        .expect("user config");
        let managed = home.path().join("managed.toml");
        std::fs::write(&managed, "[model]\nmodel = \"managed-model\"\n").expect("managed");
        let layered = load_with(home.path(), Some(managed.clone())).expect("load");
        assert_eq!(layered.user.model.model, "user-model");
        assert_eq!(layered.effective.model.model, "managed-model");
        assert_eq!(
            layered.effective.permissions.mode,
            layered.user.permissions.mode
        );
        assert_eq!(layered.managed_sections(), vec!["model".to_string()]);
        assert!(layered.is_managed("model") && !layered.is_managed("permissions"));
        assert_eq!(layered.managed.map(|m| m.path), Some(managed));
    }

    #[test]
    fn without_a_managed_document_the_user_file_is_the_effective_config() {
        let home = home();
        assert!(read_layered(home.path()).expect("load").is_none());
        std::fs::write(home.path().join("config.toml"), "[model]\nmodel = \"m\"\n").expect("user");
        let layered = load_with(home.path(), None).expect("load");
        assert!(layered.user_present() && layered.managed.is_none());
        assert!(layered.managed_sections().is_empty());
        assert_eq!(
            read_layered(home.path())
                .expect("load")
                .map(|c| c.model.model),
            Some("m".to_string())
        );
    }

    #[test]
    fn managed_policy_statements_rank_above_the_user_layer() {
        let home = home();
        let managed = home.path().join("managed.toml");
        std::fs::write(
            &managed,
            "[[policy.statements]]\neffect = \"deny\"\naction = \"provider.use\"\nresource = \"*\"\n",
        )
        .expect("managed");
        std::fs::write(
            home.path().join("config.toml"),
            "[[policy.statements]]\neffect = \"allow\"\naction = \"provider.use\"\nresource = \"*\"\n",
        )
        .expect("user");
        let layered = load_with(home.path(), Some(managed)).expect("load");
        let statements = layered.effective.policy_statements();
        assert_eq!(statements.len(), 2);
        assert_eq!(statements[0].effect, crate::PolicyEffect::Allow);
        assert_eq!(statements[1].effect, crate::PolicyEffect::Deny);
        assert!(layered.is_managed("policy"));
    }

    #[test]
    fn managed_path_prefers_the_variable_and_ignores_missing_files() {
        let home = home();
        let file = home.path().join("managed.toml");
        assert!(managed_path(Some(file.to_str().unwrap())).is_none());
        std::fs::write(&file, "").expect("managed");
        assert_eq!(
            managed_path(Some(file.to_str().unwrap())),
            Some(file.clone())
        );
        assert_eq!(managed_path(Some("   ")), managed_path(None));
        assert_eq!(managed_path(None), None);
    }

    #[test]
    fn atomic_writes_are_private_and_replace_the_previous_document() {
        let home = home();
        let path = home.path().join("nested").join("config.toml");
        write_toml_atomic(&path, "a = 1\n").expect("write");
        write_toml_atomic(&path, "b = 2\n").expect("rewrite");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "b = 2\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }
}
