//! Backend selection (old `Kaos/src/sandbox/selection.ts`): bwrap is the only
//! Linux backend wired; a preferred backend pin never substitutes another.

use crate::probe::SandboxProbe;
use crate::types::{SandboxAvailability, SandboxMode, SandboxSelection};

/// Ordered auto-selection preference. `bwrap+landlock` is used alone when
/// pinned or when `deny_read_paths` excludes plain `bwrap`/`seccomp`.
pub const BACKEND_PREFERENCE: &[&str] = &[
    "bwrap",
    "bwrap+landlock",
    "landlock",
    "seccomp",
    "seatbelt",
    "appcontainer",
];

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

/// Select from a full per-kernel probe. A pinned backend is never substituted;
/// with `require_read_denial` auto-selection only considers backends that can
/// enforce `deny_read_paths` (`landlock`, `bwrap+landlock`).
pub fn select_backend_from_probe(
    mode: SandboxMode,
    probe: &SandboxProbe,
    preferred_backend: Option<&str>,
) -> SandboxSelection {
    select_backend_from_probe_with(mode, probe, preferred_backend, false)
}

/// Like [`select_backend_from_probe`], optionally restricting auto-selection
/// to backends that support `deny_read_paths`.
pub fn select_backend_from_probe_with(
    mode: SandboxMode,
    probe: &SandboxProbe,
    preferred_backend: Option<&str>,
    require_read_denial: bool,
) -> SandboxSelection {
    if let Some(preferred_raw) = preferred_backend {
        let preferred = preferred_raw.trim().to_ascii_lowercase();
        match probe.composed_availability(&preferred) {
            Some(availability) if availability.available => {
                return SandboxSelection {
                    backend: Some(availability.backend),
                    enabled: true,
                    reason: "sandbox-available",
                    message: format!("{preferred} sandbox is available and selected"),
                    availability: Some(availability),
                };
            }
            Some(availability) => {
                let why = availability
                    .reason
                    .clone()
                    .unwrap_or_else(|| format!("no availability probe ran for {preferred}"));
                return refused_preference(&preferred, &why);
            }
            None => {
                let why = format!("no availability probe ran for {preferred}");
                return refused_preference(&preferred, &why);
            }
        }
    }
    for backend in BACKEND_PREFERENCE {
        if require_read_denial && !probe.supports_read_denial(backend) {
            continue;
        }
        if let Some(availability) = probe.composed_availability(backend)
            && availability.available
        {
            return SandboxSelection {
                backend: Some(availability.backend),
                enabled: true,
                reason: "sandbox-available",
                message: format!("{} sandbox is available and selected", availability.backend),
                availability: Some(availability),
            };
        }
    }
    SandboxSelection {
        backend: None,
        enabled: false,
        reason: "sandbox-unavailable",
        message: unavailable_message(mode),
        availability: None,
    }
}

fn refused_preference(preferred: &str, why: &str) -> SandboxSelection {
    SandboxSelection {
        backend: None,
        enabled: false,
        reason: "preferred-backend-unavailable",
        message: format!(
            "preferred sandbox backend {preferred} is unavailable ({why}); the selection              refuses to substitute a different backend, so commands run unsandboxed"
        ),
        availability: None,
    }
}
