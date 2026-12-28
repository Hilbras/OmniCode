//! Backend selection (old `Kaos/src/sandbox/selection.ts`): bwrap is the only
//! Linux backend wired; a preferred backend pin never substitutes another.

use crate::types::{SandboxAvailability, SandboxMode, SandboxSelection};

/// Ordered by preference (old `SANDBOX_BACKEND_PREFERENCE`); only `bwrap` is
/// wired on Linux — the rest have no enforcement here.
pub const BACKEND_PREFERENCE: &[&str] = &["bwrap"];

fn unavailable_message(mode: SandboxMode) -> String {
    match mode {
        SandboxMode::Off => "sandbox is off".into(),
        SandboxMode::Auto => {
            "no OS sandbox backend is available; commands run directly (auto mode)".into()
        }
        SandboxMode::Required => {
            "no OS sandbox backend is available; required mode refuses to run commands".into()
        }
    }
}

/// Select the backend from the probe result.
pub fn select_backend(
    mode: SandboxMode,
    availability: &SandboxAvailability,
    preferred_backend: Option<&str>,
) -> SandboxSelection {
    if let Some(preferred) = preferred_backend {
        if availability.backend == preferred && availability.available {
            return SandboxSelection {
                backend: Some(availability.backend),
                enabled: true,
                reason: "sandbox-available",
                message: format!("{preferred} sandbox is available and selected"),
                availability: Some(availability.clone()),
            };
        }
        let why = availability
            .reason
            .clone()
            .unwrap_or_else(|| format!("no availability probe ran for {preferred}"));
        return SandboxSelection {
            backend: None,
            enabled: false,
            reason: "preferred-backend-unavailable",
            message: format!(
                "preferred sandbox backend {preferred} is unavailable ({why}); the selection \
                 refuses to substitute a different backend, so commands run unsandboxed"
            ),
            availability: None,
        };
    }
    if availability.available {
        return SandboxSelection {
            backend: Some(availability.backend),
            enabled: true,
            reason: "sandbox-available",
            message: format!("{} sandbox is available and selected", availability.backend),
            availability: Some(availability.clone()),
        };
    }
    SandboxSelection {
        backend: None,
        enabled: false,
        reason: "sandbox-unavailable",
        message: unavailable_message(mode),
        availability: None,
    }
}
