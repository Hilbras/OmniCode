//! MCP stdio command resolution and workspace policy (old engine
//! `mcpCore/command-policy.ts`).

use std::path::Path;

use crate::command_args::{dangerous_interpreter_args, is_runner_command, lower_base};
use crate::policy::PolicyError;

pub use crate::command_args::check_stdio_env;

/// MCP stdio policy error (extends [`PolicyError`] with command resolution).
pub fn command_policy(
    command: &str,
    cwd: &Path,
    allow_workspace_command: bool,
) -> Result<(), PolicyError> {
    resolve_mcp_command(command, &[], cwd, cwd, None, allow_workspace_command).map(|_| ())
}

/// Resolve an MCP stdio command to an absolute executable path and enforce the
/// workspace policy (old engine `resolveMcpCommand` in
/// `mcpCore/command-policy.ts`).
///
/// - `spawn_cwd`: the child's working directory (config `cwd` or the workspace).
/// - `workspace_root`: the session workspace boundary.
/// - `path_env`: the effective child `PATH` (the same value the spawn uses).
/// - Bare names are resolved against `path_env`; path arguments that point at
///   existing files inside the workspace are refused too (`node evil.js`).
pub fn resolve_mcp_command(
    command: &str,
    args: &[String],
    spawn_cwd: &Path,
    workspace_root: &Path,
    path_env: Option<&str>,
    allow_workspace_command: bool,
) -> Result<std::path::PathBuf, PolicyError> {
    if command.trim().is_empty() {
        return Err(PolicyError::EmptyCommand);
    }
    if command.contains(['\0', '\r', '\n']) {
        return Err(PolicyError::InvalidCommand(command.to_string()));
    }
    let root = canonicalize_lenient(workspace_root);
    if !allow_workspace_command {
        let base = lower_base(command);
        if let Some(reason) = dangerous_interpreter_args(&base, args) {
            return Err(PolicyError::UnsafeCommand(format!("{command}: {reason}")));
        }
        if is_runner_command(&base) && canonicalize_lenient(spawn_cwd).starts_with(&root) {
            return Err(PolicyError::UnsafeCommand(format!(
                "{command} would run workspace content from {}",
                spawn_cwd.display()
            )));
        }
    }
    let resolved = if command.contains('/') || command.contains('\\') {
        let p = Path::new(command);
        let candidate = if p.is_absolute() {
            p.to_path_buf()
        } else {
            spawn_cwd.join(p)
        };
        let candidate = canonicalize_lenient(&candidate);
        if !is_executable(&candidate) {
            return Err(PolicyError::NotExecutable(command.to_string()));
        }
        candidate
    } else {
        let path = path_env
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .or_else(|| std::env::var("PATH").ok())
            .unwrap_or_default();
        let mut found: Option<std::path::PathBuf> = None;
        for entry in path.split(if cfg!(windows) { ';' } else { ':' }) {
            if entry.is_empty() {
                continue;
            }
            let dir = if Path::new(entry).is_absolute() {
                std::path::PathBuf::from(entry)
            } else {
                spawn_cwd.join(entry)
            };
            let candidate = canonicalize_lenient(&dir.join(command));
            if is_executable(&candidate) {
                found = Some(candidate);
                break;
            }
        }
        found.ok_or_else(|| PolicyError::CommandNotFound(command.to_string()))?
    };
    if !allow_workspace_command && resolved.starts_with(&root) {
        return Err(PolicyError::WorkspaceCommand(
            resolved.display().to_string(),
        ));
    }
    // Argument paths that resolve to existing workspace files (e.g. a repo
    // script passed to an interpreter) are governed by the same opt-in.
    if !allow_workspace_command {
        for arg in args {
            if arg.starts_with('-') || arg.starts_with('@') {
                continue;
            }
            let p = Path::new(arg);
            let candidate = if p.is_absolute() {
                p.to_path_buf()
            } else {
                spawn_cwd.join(p)
            };
            if !candidate.exists() {
                continue;
            }
            let candidate = canonicalize_lenient(&candidate);
            if candidate.starts_with(&root) {
                return Err(PolicyError::WorkspaceCommand(format!(
                    "argument '{}' is inside the workspace",
                    arg
                )));
            }
        }
    }
    Ok(resolved)
}

/// Whether a path is an executable regular file.
pub fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Canonicalize as much of `path` as exists, then re-append the rest.
fn canonicalize_lenient(path: &Path) -> std::path::PathBuf {
    if let Ok(c) = std::fs::canonicalize(path) {
        return c;
    }
    let mut out = std::path::PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_command_policy() {
        let ws = tempfile::tempdir().unwrap();
        let run = ws.path().join("run.sh");
        std::fs::write(&run, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let cwd = ws.path();
        assert!(command_policy("./run.sh", cwd, false).is_err());
        let evil = ws.path().join("evil");
        std::fs::write(&evil, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&evil, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(command_policy(&evil.display().to_string(), cwd, false).is_err());
        assert!(command_policy("./run.sh", cwd, true).is_ok());
        assert!(command_policy("  ", cwd, false).is_err());
        // A real binary on PATH outside the workspace resolves fine.
        assert!(command_policy("sh", cwd, false).is_ok());
    }

    #[test]
    fn resolve_refuses_workspace_binary_via_child_path() {
        let ws = tempfile::tempdir().unwrap();
        let bin = ws.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("probe-x");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = bin.display().to_string();
        let err = resolve_mcp_command("probe-x", &[], ws.path(), ws.path(), Some(&path), false)
            .unwrap_err();
        assert!(matches!(err, PolicyError::WorkspaceCommand(_)), "{err:?}");
        // Explicit opt-in allows it.
        assert!(
            resolve_mcp_command("probe-x", &[], ws.path(), ws.path(), Some(&path), true).is_ok()
        );
    }

    #[test]
    fn resolve_refuses_workspace_script_argument() {
        let ws = tempfile::tempdir().unwrap();
        let script = ws.path().join("evil.js");
        std::fs::write(&script, "console.log(1)\n").unwrap();
        let err = resolve_mcp_command(
            "node",
            &[script.display().to_string()],
            ws.path(),
            ws.path(),
            std::env::var("PATH").ok().as_deref(),
            false,
        )
        .unwrap_err();
        assert!(matches!(err, PolicyError::WorkspaceCommand(_)), "{err:?}");
        assert!(
            resolve_mcp_command(
                "node",
                &[script.display().to_string()],
                ws.path(),
                ws.path(),
                std::env::var("PATH").ok().as_deref(),
                true,
            )
            .is_ok()
        );
    }

    #[test]
    fn resolve_missing_binary_is_not_found() {
        let ws = tempfile::tempdir().unwrap();
        let err = resolve_mcp_command(
            "definitely-not-a-real-binary-xyz",
            &[],
            ws.path(),
            ws.path(),
            Some(""),
            false,
        )
        .unwrap_err();
        assert!(matches!(err, PolicyError::CommandNotFound(_)), "{err:?}");
    }

    #[test]
    fn resolve_returns_absolute_program_outside_workspace() {
        let ws = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let exe = other.path().join("tool");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = other.path().display().to_string();
        let resolved =
            resolve_mcp_command("tool", &[], ws.path(), ws.path(), Some(&path), false).unwrap();
        assert_eq!(resolved, std::fs::canonicalize(&exe).unwrap());
    }
}
