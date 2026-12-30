//! Shared shell-command validation for sandbox plan builders.

use crate::types::{SandboxError, SandboxPolicy};

/// Validate a shell command line and shell path and return the shell argv
/// (`[shell_path, "-c", command_line]`).
pub(crate) fn shell_argv(
    command_line: &str,
    shell_path: &str,
) -> Result<Vec<String>, SandboxError> {
    if command_line.is_empty() {
        return Err(SandboxError::InvalidRequest(
            "command must be a non-empty string".into(),
        ));
    }
    if command_line.contains('\0') {
        return Err(SandboxError::InvalidRequest(
            "command must not contain NUL bytes".into(),
        ));
    }
    if !shell_path.starts_with('/') || shell_path.contains('\0') || shell_path.contains('\n') {
        return Err(SandboxError::InvalidRequest(format!(
            "shell path must be an absolute path without shell metacharacters: {shell_path}"
        )));
    }
    Ok(vec![
        shell_path.to_string(),
        "-c".to_string(),
        command_line.to_string(),
    ])
}

/// Resolve and validate the plan cwd from the policy.
pub(crate) fn plan_cwd(policy: &SandboxPolicy) -> Result<std::path::PathBuf, SandboxError> {
    let (_, cwd) = crate::paths::resolve_plan_paths(policy)?;
    Ok(cwd.into())
}
