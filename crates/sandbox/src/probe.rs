//! Bubblewrap availability probe (old `Kaos/src/sandbox/availability.ts`).
//!
//! Probes `bwrap --version` and a minimal `--unshare-all --ro-bind / / -- true`
//! run. Every probe is a short subprocess with a timeout; no shell is used.

use std::process::{Command, Stdio};
use std::time::Duration;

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
