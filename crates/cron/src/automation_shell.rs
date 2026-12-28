//! Fixed shell-action runner for automations (bounded output, optional timeout).

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::limits::AUTOMATION_MAX_OUTPUT_BYTES;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellOutcome {
    pub exit_code: Option<i32>,
    pub output: String,
}

/// Run `command` with `/bin/bash -c` in `directory` (fixed command, closed
/// stdin, bounded combined output). Non-zero exits are returned as an outcome
/// so callers can treat them as failures with the output attached.
pub fn run_shell(
    command: &str,
    directory: &Path,
    timeout_ms: Option<i64>,
) -> Result<ShellOutcome, String> {
    let mut child = Command::new("/bin/bash")
        .arg("-c")
        .arg(command)
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to start shell: {e}"))?;
    let limit = AUTOMATION_MAX_OUTPUT_BYTES;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_thread = std::thread::spawn(move || read_bounded(stdout, limit));
    let err_thread = std::thread::spawn(move || read_bounded(stderr, limit));
    let started = Instant::now();
    let status = loop {
        if let Some(ms) = timeout_ms.filter(|ms| *ms > 0)
            && started.elapsed() >= Duration::from_millis(ms as u64)
        {
            let _ = child.kill();
            let _ = child.wait();
            let _ = out_thread.join();
            let _ = err_thread.join();
            return Err(format!("shell action timed out after {ms} ms"));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(err) => return Err(format!("failed waiting for shell: {err}")),
        }
    };
    let stdout_text = out_thread.join().unwrap_or_default();
    let stderr_text = err_thread.join().unwrap_or_default();
    let mut output = stdout_text;
    if !stderr_text.is_empty() {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(&stderr_text);
    }
    Ok(ShellOutcome {
        exit_code: status.code(),
        output: crate::automation::bound_output(&output),
    })
}

fn read_bounded<R: Read>(reader: Option<R>, limit: usize) -> String {
    let Some(reader) = reader else {
        return String::new();
    };
    let mut buf = Vec::new();
    let _ = reader.take((limit + 1) as u64).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).to_string()
}
