//! `--agent <name>` / `--agent-file <path>` resolution and conflict rules
//! (spec 0019d). Agent flags bind a new session only.

use std::path::{Path, PathBuf};

use omnicode_sdk::subagent::{load_explicit_agent, validate_agent_name};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSelection {
    pub name: String,
    pub file: Option<PathBuf>,
}

/// Resolve agent flags for a new session. Rejects combining flags with each
/// other or with `--session`/`--continue`; parses `--agent-file` fatally.
pub fn resolve_agent_selection(
    agent: Option<&str>,
    agent_file: Option<&Path>,
    resume: Option<&str>,
    continue_last: bool,
    cwd: &Path,
) -> Result<Option<AgentSelection>, String> {
    if (agent.is_some() || agent_file.is_some()) && (resume.is_some() || continue_last) {
        return Err(
            "Cannot combine --agent/--agent-file with --session/--continue: the agent is bound at session creation and the bound agent is restored automatically on resume."
                .into(),
        );
    }
    if agent.is_some() && agent_file.is_some() {
        return Err("Cannot combine --agent with --agent-file.".into());
    }
    if let Some(raw) = agent {
        let name = raw.trim();
        if name.is_empty() {
            return Err("--agent must not be empty.".into());
        }
        validate_agent_name(name).map_err(|e| format!("Invalid --agent value '{raw}': {e}"))?;
        return Ok(Some(AgentSelection {
            name: name.to_string(),
            file: None,
        }));
    }
    if let Some(raw_path) = agent_file {
        if raw_path.as_os_str().is_empty() {
            return Err("--agent-file must not be empty.".into());
        }
        let path = if raw_path.is_absolute() {
            raw_path.to_path_buf()
        } else {
            cwd.join(raw_path)
        };
        let profile = load_explicit_agent(&path)
            .map_err(|e| format!("Invalid agent file \"{}\": {e}", path.display()))?;
        return Ok(Some(AgentSelection {
            name: profile.name,
            file: Some(path),
        }));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_agent_and_file_and_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path();
        assert_eq!(
            resolve_agent_selection(None, None, None, false, cwd).unwrap(),
            None
        );
        let selected = resolve_agent_selection(Some("coder"), None, None, false, cwd)
            .unwrap()
            .unwrap();
        assert_eq!(selected.name, "coder");
        assert!(selected.file.is_none());
        assert!(
            resolve_agent_selection(Some("Bad_Name"), None, None, false, cwd)
                .unwrap_err()
                .contains("kebab-case")
        );
        let conflict =
            resolve_agent_selection(Some("coder"), None, Some("s-1"), false, cwd).unwrap_err();
        assert!(conflict.contains("Cannot combine --agent/--agent-file with --session/--continue"));
        assert!(
            resolve_agent_selection(None, Some(Path::new("a.md")), None, true, cwd)
                .unwrap_err()
                .contains("Cannot combine --agent/--agent-file")
        );
        assert!(
            resolve_agent_selection(Some("coder"), Some(Path::new("a.md")), None, false, cwd)
                .unwrap_err()
                .contains("Cannot combine --agent with --agent-file")
        );
        let file = cwd.join("reviewer.md");
        std::fs::write(&file, "---\ndescription: Reviews code\n---\nReview body\n").unwrap();
        let from_file =
            resolve_agent_selection(None, Some(Path::new("reviewer.md")), None, false, cwd)
                .unwrap()
                .unwrap();
        assert_eq!(from_file.name, "reviewer");
        assert_eq!(from_file.file, Some(file));
        let missing =
            resolve_agent_selection(None, Some(Path::new("missing.md")), None, false, cwd)
                .unwrap_err();
        assert!(missing.contains("Invalid agent file"), "{missing}");
    }
}
