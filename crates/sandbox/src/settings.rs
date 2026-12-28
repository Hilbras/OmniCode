//! Sandbox settings handed to the Bash tool (resolved from config + env by
//! the SDK; kept as plain data so the tools crate stays config-free).

use crate::types::SandboxMode;

/// Resolved sandbox settings for one turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxSettings {
    pub mode: SandboxMode,
    /// Preferred backend pin (never substituted when unavailable).
    pub backend: Option<String>,
    /// Share the host network namespace.
    pub network_shared: bool,
    /// Write allowlist inside the workspace.
    pub write_roots: Option<Vec<String>>,
}

impl Default for SandboxSettings {
    fn default() -> Self {
        Self {
            mode: SandboxMode::Off,
            backend: None,
            network_shared: false,
            write_roots: None,
        }
    }
}

impl SandboxSettings {
    /// Whether any sandbox work should be attempted.
    pub fn is_enabled(&self) -> bool {
        self.mode != SandboxMode::Off
    }
}
