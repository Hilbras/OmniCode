//! Typed plugin errors (no panics on IO or malformed manifests).

use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum PluginError {
    #[error("plugin io: {0}")]
    Io(String),
    #[error("plugin manifest at {path}: {message}")]
    Manifest { path: PathBuf, message: String },
    #[error("plugin '{plugin}' manifest at {path}: field '{field}': {message}")]
    Field {
        plugin: String,
        path: PathBuf,
        field: String,
        message: String,
    },
    #[error("plugin '{0}' is not installed")]
    NotFound(String),
    #[error("plugin '{0}' is already installed")]
    AlreadyExists(String),
    #[error("invalid plugin source {0}: {1}")]
    Source(String, String),
}

impl PluginError {
    pub fn manifest(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        PluginError::Manifest {
            path: path.into(),
            message: message.into(),
        }
    }

    pub fn field(
        plugin: impl Into<String>,
        path: impl Into<PathBuf>,
        field: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        PluginError::Field {
            plugin: plugin.into(),
            path: path.into(),
            field: field.into(),
            message: message.into(),
        }
    }
}

pub type Result<T> = std::result::Result<T, PluginError>;
