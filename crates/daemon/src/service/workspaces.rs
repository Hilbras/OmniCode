//! Workspace roots of one session (spec 0025e R43): the config
//! `[workspace] additional_dirs`, the repo-local `.omnicode/local.toml` list
//! and `/add-dir`, reusing the SDK workspace helpers the TUI uses.

use std::path::Path;

use omnicode_sdk::workspace;
use serde_json::json;

use crate::error::{ApiError, ApiErrorCode};
use crate::service::map_sdk_error;

/// One additional workspace root as the API reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceRoots {
    /// Effective roots (config + trusted project-local), canonical strings.
    pub roots: Vec<String>,
    /// Raw `.omnicode/local.toml` entries.
    pub local: Vec<String>,
}

pub fn list(config: &omnicode_config::Config, work_dir: &Path) -> WorkspaceRoots {
    WorkspaceRoots {
        roots: workspace::additional_dir_strings_trusted(config, work_dir, true),
        local: workspace::local_dirs(work_dir).unwrap_or_default(),
    }
}

/// Add one directory to the workspace (`/add-dir <path>`) and return the
/// effective roots afterwards.
pub fn add(
    config: &omnicode_config::Config,
    work_dir: &Path,
    raw: &str,
) -> Result<WorkspaceRoots, ApiError> {
    let local = workspace::add_dir(work_dir, raw).map_err(map_sdk_error)?;
    let roots = workspace::additional_dir_strings_trusted(config, work_dir, true);
    Ok(WorkspaceRoots { roots, local })
}

/// Remove one entry from `.omnicode/local.toml` (the config list stays).
pub fn remove(
    config: &omnicode_config::Config,
    work_dir: &Path,
    raw: &str,
) -> Result<WorkspaceRoots, ApiError> {
    let target = std::fs::canonicalize(if Path::new(raw).is_absolute() {
        std::path::PathBuf::from(raw)
    } else {
        work_dir.join(raw)
    })
    .map_err(|error| {
        ApiError::new(
            ApiErrorCode::InvalidRequest,
            format!("workspace directory '{raw}' is not accessible: {error}"),
        )
    })?;
    let mut section = omnicode_config::read_local_workspace(work_dir)
        .map_err(|error| ApiError::new(ApiErrorCode::Internal, error.to_string()))?;
    let before = section.additional_dirs.len();
    section.additional_dirs.retain(|entry| {
        let path = Path::new(entry);
        let resolved = if path.is_absolute() {
            path.to_path_buf()
        } else {
            work_dir.join(path)
        };
        std::fs::canonicalize(&resolved)
            .map(|path| path != target)
            .unwrap_or(true)
    });
    if section.additional_dirs.len() == before {
        return Err(ApiError::new(
            ApiErrorCode::NotFound,
            format!("'{raw}' is not an additional workspace directory"),
        ));
    }
    omnicode_config::write_local_workspace(work_dir, &section)
        .map_err(|error| ApiError::new(ApiErrorCode::Internal, error.to_string()))?;
    let roots = workspace::additional_dir_strings_trusted(config, work_dir, true);
    Ok(WorkspaceRoots {
        roots,
        local: section.additional_dirs,
    })
}

/// JSON body of a workspace mutation.
pub fn roots_json(roots: &WorkspaceRoots, work_dir: &Path) -> serde_json::Value {
    json!({
        "work_dir": work_dir.display().to_string(),
        "additional_dirs": roots.roots,
        "local_dirs": roots.local,
    })
}
