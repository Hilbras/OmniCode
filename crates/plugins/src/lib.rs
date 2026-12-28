//! OmniCode plugins (spec 0024b): declarative manifests, validation, install
//! sources and contribution loaders for skills, agents, MCP servers, hooks,
//! slash commands and system-prompt instructions.
//!
//! Plugins are declarative only: no code executes at parse/install time.

pub mod commands;
pub mod contributions;
pub mod error;
pub mod limits;
pub mod manifest;
mod manifest_paths;
pub mod sources;

pub use commands::{PluginCommand, load_commands};
pub use contributions::{
    PluginContributions, build_contributions, contributions_for, enabled_ids, host_version,
    load_contributions, plugin_hook_def,
};
pub use error::{PluginError, Result};
pub use manifest::{
    Engines, PluginManifest, ValidatedManifest, load_manifest, manifest_path, valid_plugin_name,
    validate_manifest_value,
};
pub use manifest_paths::safe_relative_path;
pub use sources::{
    InstalledPlugin, InstalledState, enabled_plugins, install_local, load_enabled, managed_dir,
    set_enabled, uninstall,
};
