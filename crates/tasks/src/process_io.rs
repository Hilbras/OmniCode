//! Process I/O helpers: pipe readers (log tee + bounded preview), process
//! group signalling and command display.

use std::fs::File;
use std::io::{Read, Write};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use omnicode_tools::contract::{ToolUpdate, UpdateKind};
use omnicode_tools::task_port::{TaskSpec, UpdateCallback};

use crate::limits::OUTPUT_PREVIEW_MAX_BYTES;
use crate::process::ProcInner;

pub(crate) fn spawn_reader<R: Read + Send + 'static>(
    mut pipe: R,
    kind: UpdateKind,
    inner: Arc<ProcInner>,
    log_file: Option<Arc<Mutex<File>>>,
    on_update: Option<UpdateCallback>,
    active: Arc<std::sync::atomic::AtomicUsize>,
) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let bytes = &buf[..n];
                    if let Some(log) = &log_file
                        && let Ok(mut file) = log.lock()
                    {
                        let _ = file.write_all(bytes);
                        let _ = file.flush();
                    }
                    let text = String::from_utf8_lossy(bytes).to_string();
                    let target = match kind {
                        UpdateKind::Stdout => &inner.stdout,
                        _ => &inner.stderr,
                    };
                    append_tail(target, &text);
                    if let Some(cb) = &on_update {
                        cb(ToolUpdate {
                            kind,
                            text,
                            percent: None,
                        });
                    }
                }
            }
        }
        active.fetch_sub(1, Ordering::SeqCst);
    });
}

/// Keep the newest `OUTPUT_PREVIEW_MAX_BYTES` bytes of a stream preview.
pub(crate) fn append_tail(target: &Mutex<String>, text: &str) {
    let mut guard = target.lock().unwrap_or_else(|e| e.into_inner());
    guard.push_str(text);
    if guard.len() > OUTPUT_PREVIEW_MAX_BYTES {
        let mut start = guard.len() - OUTPUT_PREVIEW_MAX_BYTES;
        while start < guard.len() && !guard.is_char_boundary(start) {
            start += 1;
        }
        *guard = guard[start..].to_string();
    }
}

#[cfg(unix)]
pub(crate) fn kill_group(pid: u32, signal: i32) {
    if pid == 0 || pid > i32::MAX as u32 {
        return;
    }
    // SAFETY: kill(2) with a negative pid signals the process group only; the
    // group was created with setpgid(pid, pid) via CommandExt::process_group.
    unsafe {
        libc::kill(-(pid as i32), signal);
    }
}

#[cfg(not(unix))]
pub(crate) fn kill_group(_pid: u32, _signal: i32) {}

/// Build the command display string from a TaskSpec.
pub(crate) fn command_string(spec: &TaskSpec) -> String {
    if spec.args.len() >= 2 && spec.args[0] == "-c" {
        spec.args[1].clone()
    } else if spec.args.is_empty() {
        spec.program.clone()
    } else {
        format!("{} {}", spec.program, spec.args.join(" "))
    }
}
