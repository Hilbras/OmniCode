//! Plugin administration for the daemon (spec 0025e R50): list installed
//! plugins with diagnostics, install from a local directory, enable/disable
//! and remove — the same operations `omnicode plugins` and the TUI run.

use std::path::Path;

use omnicode_sdk::plugins::sources::{install_local, set_enabled, uninstall};
use omnicode_sdk::plugins_runtime;

use crate::error::{ApiError, ApiErrorCode};

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ApiErrorCode::InvalidRequest, message)
}

/// Installed plugins, their diagnostics and the engine host version.
pub fn list(home: &Path, config: &omnicode_config::Config) -> serde_json::Value {
    let installed = plugins_runtime::installed(home);
    let diagnostics = plugins_runtime::diagnostics(home, config);
    serde_json::json!({
        "plugins": installed,
        "diagnostics": diagnostics,
        "engine_host_version": plugins_runtime::engine_host_version(),
    })
}

/// Install a plugin from a local directory (validated manifest required).
pub fn install(
    home: &Path,
    config: &omnicode_config::Config,
    source_dir: &str,
) -> Result<serde_json::Value, ApiError> {
    let source = Path::new(source_dir.trim());
    if source_dir.trim().is_empty() || !source.is_dir() {
        return Err(invalid(format!(
            "plugin source '{source_dir}' is not a directory"
        )));
    }
    install_local(home, source, plugins_runtime::engine_host_version())
        .map_err(|error| invalid(error.to_string()))?;
    Ok(list(home, config))
}

/// Enable or disable one installed plugin.
pub fn set(
    home: &Path,
    config: &omnicode_config::Config,
    id: &str,
    enabled: bool,
) -> Result<serde_json::Value, ApiError> {
    set_enabled(home, id, enabled).map_err(|error| match error {
        omnicode_sdk::plugins::PluginError::NotFound(_) => {
            ApiError::new(ApiErrorCode::NotFound, format!("unknown plugin '{id}'"))
        }
        other => ApiError::new(ApiErrorCode::Internal, other.to_string()),
    })?;
    Ok(list(home, config))
}

/// Remove an installed plugin.
pub fn remove(
    home: &Path,
    config: &omnicode_config::Config,
    id: &str,
) -> Result<serde_json::Value, ApiError> {
    uninstall(home, id).map_err(|error| match error {
        omnicode_sdk::plugins::PluginError::NotFound(_) => {
            ApiError::new(ApiErrorCode::NotFound, format!("unknown plugin '{id}'"))
        }
        other => ApiError::new(ApiErrorCode::Internal, other.to_string()),
    })?;
    Ok(list(home, config))
}
