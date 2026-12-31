//! Single-instance lock (`daemon.lock` flock) and pid file (`daemon.pid`,
//! mode 0600) under the OmniCode home directory.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::DaemonError;
use crate::state::ensure_private_dir;

const LOCK_FILE: &str = "daemon.lock";
const PID_FILE: &str = "daemon.pid";

/// Path of the running instance's pid/connection file under `home`.
pub fn pid_path(home: &Path) -> PathBuf {
    home.join(PID_FILE)
}

/// Connection info published in `daemon.pid`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceInfo {
    pub pid: u32,
    pub http: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket: Option<String>,
    pub started_at_ms: i64,
}

/// Held exclusive lock; dropping releases the flock and removes the pid file.
pub struct InstanceLock {
    pid_path: PathBuf,
    _lock_file: File,
}

impl InstanceLock {
    /// Acquire the per-home lock or report the running instance's address.
    pub fn acquire(home: &Path) -> Result<Self, DaemonError> {
        ensure_private_dir(home)?;
        let lock_path = home.join(LOCK_FILE);
        let pid_path = pid_path(home);
        let lock_file = open_private(&lock_path)?;
        if !try_lock(&lock_file)? {
            let info = read_instance_info(&pid_path);
            let (address, pid) = match info {
                Some(info) => (info.http, info.pid),
                None => ("unknown".to_string(), 0),
            };
            return Err(DaemonError::AlreadyRunning { address, pid });
        }
        Ok(Self {
            pid_path,
            _lock_file: lock_file,
        })
    }

    /// Publish `daemon.pid` atomically (0600).
    pub fn write_info(&self, info: &InstanceInfo) -> Result<(), DaemonError> {
        let tmp = self.pid_path.with_extension("pid.tmp");
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        {
            use std::io::Write as _;
            let data = serde_json::to_vec_pretty(info)
                .map_err(|e| DaemonError::Internal(e.to_string()))?;
            options.open(&tmp)?.write_all(&data)?;
        }
        std::fs::rename(&tmp, &self.pid_path)?;
        Ok(())
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.pid_path);
    }
}

fn open_private(path: &Path) -> Result<File, DaemonError> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}

#[cfg(unix)]
fn try_lock(file: &File) -> Result<bool, DaemonError> {
    use std::os::unix::io::AsRawFd;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        return Ok(true);
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::EWOULDBLOCK) || error.raw_os_error() == Some(libc::EAGAIN)
    {
        Ok(false)
    } else {
        Err(DaemonError::Io(error))
    }
}

#[cfg(not(unix))]
fn try_lock(_file: &File) -> Result<bool, DaemonError> {
    Ok(true)
}

/// Read the running instance's info (missing/corrupt → `None`).
pub fn read_instance_info(pid_path: &Path) -> Option<InstanceInfo> {
    let text = std::fs::read_to_string(pid_path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Resolved socket path: configured (absolute or relative to `home`) else
/// `<home>/daemon.sock`.
pub fn resolve_socket_path(home: &Path, configured: Option<&str>) -> PathBuf {
    match configured.map(str::trim).filter(|value| !value.is_empty()) {
        Some(raw) => {
            let path = Path::new(raw);
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                home.join(path)
            }
        }
        None => home.join("daemon.sock"),
    }
}
