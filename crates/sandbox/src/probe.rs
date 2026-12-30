//! Bubblewrap availability probe (old `Kaos/src/sandbox/availability.ts`).
//!
//! Probes `bwrap --version` and a minimal `--unshare-all --ro-bind / / -- true`
//! run. Every probe is a short subprocess with a timeout; no shell is used.

use std::process::{Command, Stdio};
use std::time::Duration;

use crate::linux::{CgroupAvailability, LandlockProbe};
use crate::types::SandboxAvailability;

/// Default probe timeout (old `DEFAULT_PROBE_TIMEOUT_MS`).
pub const DEFAULT_PROBE_TIMEOUT_MS: u64 = 5_000;

fn parse_bwrap_version(stdout: &str) -> Option<String> {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return None;
    }
    for line in trimmed.lines() {
        if let Some(rest) = line.split_whitespace().find(|w| {
            // "bubblewrap 0.11.1": the token after the word bubblewrap.
            w.starts_with(|c: char| c.is_ascii_digit())
        }) {
            return Some(rest.trim().to_string());
        }
    }
    trimmed.lines().next().map(|s| s.to_string())
}

fn run_probe(program: &str, args: &[&str], timeout_ms: u64) -> (bool, Option<i32>, String, String) {
    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => return (false, None, String::new(), e.to_string()),
    };
    let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return (false, None, String::new(), "probe timed out".into());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return (false, None, String::new(), e.to_string()),
        }
    }
    match child.wait_with_output() {
        Ok(out) => {
            let code = out.status.code();
            let ok = out.status.success();
            (
                ok,
                code,
                String::from_utf8_lossy(&out.stdout).to_string(),
                String::from_utf8_lossy(&out.stderr).to_string(),
            )
        }
        Err(e) => (false, None, String::new(), e.to_string()),
    }
}

fn summarise_failure(code: Option<i32>, stderr: &str, error: &str) -> String {
    let detail = stderr.trim();
    if !detail.is_empty() {
        return detail.to_string();
    }
    if !error.trim().is_empty() {
        return error.trim().to_string();
    }
    format!("exit code {}", code.unwrap_or(-1))
}

/// Probe bubblewrap on the host (Linux only).
pub fn probe_bwrap(timeout_ms: u64) -> SandboxAvailability {
    if !cfg!(target_os = "linux") {
        return SandboxAvailability::unavailable(format!(
            "bwrap requires Linux (host platform: {})",
            std::env::consts::OS
        ));
    }
    let (ok, code, stdout, stderr) = run_probe("bwrap", &["--version"], timeout_ms);
    let version = parse_bwrap_version(&stdout);
    if !ok {
        return SandboxAvailability {
            backend: "bwrap",
            available: false,
            version,
            reason: Some(format!(
                "bwrap --version failed: {}",
                summarise_failure(code, &stderr, "")
            )),
        };
    }
    let (ok, code, _stdout, stderr) = run_probe(
        "bwrap",
        &["--unshare-all", "--ro-bind", "/", "/", "--", "/bin/true"],
        timeout_ms,
    );
    if !ok {
        return SandboxAvailability {
            backend: "bwrap",
            available: false,
            version,
            reason: Some(format!(
                "bwrap --unshare-all is unavailable: {}",
                summarise_failure(code, &stderr, "")
            )),
        };
    }
    SandboxAvailability {
        backend: "bwrap",
        available: true,
        version,
        reason: None,
    }
}

/// Probe macOS `sandbox-exec` with a minimal permissive profile.
pub fn probe_seatbelt(timeout_ms: u64) -> SandboxAvailability {
    if !cfg!(target_os = "macos") {
        return SandboxAvailability::new(
            "seatbelt",
            false,
            None,
            Some(format!(
                "seatbelt requires macOS (host platform: {})",
                std::env::consts::OS
            )),
        );
    }
    let profile = "(version 1)\n(allow default)\n";
    let (ok, code, _stdout, stderr) = run_probe(
        "sandbox-exec",
        &["-p", profile, "/usr/bin/true"],
        timeout_ms,
    );
    if ok {
        SandboxAvailability::new("seatbelt", true, None, None)
    } else {
        SandboxAvailability::new(
            "seatbelt",
            false,
            None,
            Some(format!(
                "sandbox-exec is unavailable: {}",
                summarise_failure(code, &stderr, "")
            )),
        )
    }
}

/// Probe `sandbox-exec` (alias for [`probe_seatbelt`]).
pub fn probe_sandbox_exec(timeout_ms: u64) -> SandboxAvailability {
    probe_seatbelt(timeout_ms)
}

/// Capability probe for the Windows AppContainer + Job Object backend.
pub fn probe_appcontainer() -> SandboxAvailability {
    crate::windows::probe_appcontainer()
}

/// Per-backend availability facts across Linux, macOS and Windows backends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxProbe {
    pub bwrap: SandboxAvailability,
    pub landlock: SandboxAvailability,
    pub landlock_abi: Option<u32>,
    pub seccomp: SandboxAvailability,
    pub cgroup: CgroupAvailability,
    /// Path to the `omnicode-sandbox-exec` helper used by `bwrap+landlock`.
    pub helper: Option<String>,
    pub seatbelt: SandboxAvailability,
    pub appcontainer: SandboxAvailability,
}

impl SandboxProbe {
    pub fn composed_availability(&self, backend: &str) -> Option<SandboxAvailability> {
        match backend {
            "bwrap" => Some(self.bwrap.clone()),
            "landlock" => Some(self.landlock.clone()),
            "seccomp" => Some(self.seccomp.clone()),
            "seatbelt" => Some(self.seatbelt.clone()),
            "appcontainer" => Some(self.appcontainer.clone()),
            "bwrap+landlock" => {
                let helper_available = self.helper.is_some();
                let available = self.bwrap.available && self.landlock.available && helper_available;
                let version = if available {
                    match (&self.bwrap.version, &self.landlock.version) {
                        (Some(bwrap), Some(landlock)) => {
                            Some(format!("bwrap {bwrap}, landlock {landlock}"))
                        }
                        (Some(bwrap), None) => Some(format!("bwrap {bwrap}")),
                        (None, Some(landlock)) => Some(format!("landlock {landlock}")),
                        (None, None) => None,
                    }
                } else {
                    None
                };
                let reason = if available {
                    None
                } else {
                    let bwrap_reason = self
                        .bwrap
                        .reason
                        .clone()
                        .unwrap_or_else(|| "unavailable".into());
                    let landlock_reason = self
                        .landlock
                        .reason
                        .clone()
                        .unwrap_or_else(|| "unavailable".into());
                    let helper_reason = if helper_available {
                        "available".to_string()
                    } else {
                        "omnicode-sandbox-exec helper binary not found".to_string()
                    };
                    Some(format!(
                        "bwrap+landlock requires both backends and the helper (bwrap: {bwrap_reason}; landlock: {landlock_reason}; helper: {helper_reason})"
                    ))
                };
                Some(SandboxAvailability::new(
                    "bwrap+landlock",
                    available,
                    version,
                    reason,
                ))
            }
            _ => None,
        }
    }

    pub fn supports_read_denial(&self, backend: &str) -> bool {
        matches!(
            backend,
            "landlock" | "bwrap+landlock" | "seatbelt" | "appcontainer"
        )
    }
}

/// Probe every platform backend (non-native backends report typed unavailable).
pub fn probe_all(timeout_ms: u64) -> SandboxProbe {
    let bwrap = probe_bwrap(timeout_ms);
    let LandlockProbe {
        available,
        abi,
        reason,
    } = crate::linux::probe_landlock();
    let landlock = SandboxAvailability::new(
        "landlock",
        available,
        abi.map(|value| format!("abi {value}")),
        reason,
    );
    let seccomp = crate::linux::probe_seccomp();
    let cgroup = crate::linux::probe_cgroup();
    let helper = crate::linux::resolve_helper_path().map(|path| path.to_string_lossy().to_string());
    let seatbelt = probe_seatbelt(timeout_ms);
    let appcontainer = probe_appcontainer();
    SandboxProbe {
        bwrap,
        landlock,
        landlock_abi: abi,
        seccomp,
        cgroup,
        helper,
        seatbelt,
        appcontainer,
    }
}

/// Backwards-compatible alias for [`probe_all`].
pub fn probe_linux(timeout_ms: u64) -> SandboxProbe {
    probe_all(timeout_ms)
}
