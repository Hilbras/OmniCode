//! Broker server lifecycle, token/OAuth-style proxy auth helpers and shared state.

use std::fmt;
use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::broker::{BrokerConfig, host_allowed};
use crate::dns::DnsPinner;
use crate::policy::EgressError;

const PROXY_USER: &str = "omnicode";

pub(crate) struct BrokerShared {
    pub(crate) config: BrokerConfig,
    pub(crate) pinner: DnsPinner,
    pub(crate) expected_proxy_auth: String,
    pub(crate) token: String,
    pub(crate) active: AtomicUsize,
}

impl BrokerShared {
    pub(crate) fn authorize(&self, headers: &[(String, String)]) -> bool {
        let Some(value) = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("proxy-authorization"))
            .map(|(_, value)| value.trim())
        else {
            return false;
        };
        constant_time_eq(value.as_bytes(), self.expected_proxy_auth.as_bytes())
            || value
                .strip_prefix("Bearer ")
                .is_some_and(|token| constant_time_eq(token.as_bytes(), self.token.as_bytes()))
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |diff, (a, b)| diff | (a ^ b))
        == 0
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn new_token() -> Result<String, EgressError> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes)
        .map_err(|e| EgressError::Broker(format!("token generation failed: {e}")))?;
    let mut out = String::with_capacity(32);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    Ok(out)
}

struct BrokerInner {
    addr: SocketAddr,
    token: String,
    shared: Arc<BrokerShared>,
    stop: Arc<AtomicBool>,
    accept_thread: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for BrokerInner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self
            .accept_thread
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = handle.join();
        }
    }
}

/// Running per-run broker. Cloning shares the same server; the server stops
/// when the last handle is dropped.
#[derive(Clone)]
pub struct RunningBroker {
    inner: Arc<BrokerInner>,
}

impl fmt::Debug for RunningBroker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunningBroker")
            .field("addr", &self.inner.addr)
            .field("token", &"<redacted>")
            .finish()
    }
}

impl RunningBroker {
    /// Start on an ephemeral loopback port.
    pub fn start(config: BrokerConfig) -> Result<Self, EgressError> {
        Self::start_on(SocketAddr::from(([127, 0, 0, 1], 0)), config)
    }

    /// Start on a specific loopback address/port (non-loopback is refused).
    pub fn start_on(addr: SocketAddr, config: BrokerConfig) -> Result<Self, EgressError> {
        if !addr.ip().is_loopback() {
            return Err(EgressError::Broker(
                "broker listener must bind a loopback address".into(),
            ));
        }
        let config = config.validate_and_normalize()?;
        let token = new_token()?;
        let listener = TcpListener::bind(addr)
            .map_err(|e| EgressError::Broker(format!("bind {addr}: {e}")))?;
        let local = listener
            .local_addr()
            .map_err(|e| EgressError::Broker(format!("local addr: {e}")))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| EgressError::Broker(format!("nonblocking listener: {e}")))?;
        let expected = format!(
            "Basic {}",
            base64_encode(format!("{PROXY_USER}:{token}").as_bytes())
        );
        let shared = Arc::new(BrokerShared {
            pinner: DnsPinner::new(config.allow_private_network),
            config,
            expected_proxy_auth: expected,
            token: token.clone(),
            active: AtomicUsize::new(0),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let thread_shared = shared.clone();
        let thread_stop = stop.clone();
        let idle_timeout = shared.config.idle_timeout;
        let handle = thread::Builder::new()
            .name("omnicode-egress-broker".into())
            .spawn(move || {
                let mut last_activity = Instant::now();
                loop {
                    if thread_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    match listener.accept() {
                        Ok((stream, _peer)) => {
                            if thread_stop.load(Ordering::SeqCst) {
                                break;
                            }
                            thread_shared.active.fetch_add(1, Ordering::SeqCst);
                            last_activity = Instant::now();
                            let shared = thread_shared.clone();
                            let _ = thread::Builder::new()
                                .name("omnicode-egress-conn".into())
                                .spawn(move || {
                                    let _ = stream.set_nonblocking(false);
                                    crate::broker_http::handle_connection(stream, &shared);
                                    shared.active.fetch_sub(1, Ordering::SeqCst);
                                });
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            if let Some(idle) = idle_timeout
                                && thread_shared.active.load(Ordering::SeqCst) == 0
                                && last_activity.elapsed() >= idle
                            {
                                break;
                            }
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(_) => thread::sleep(Duration::from_millis(5)),
                    }
                }
            })
            .map_err(|e| EgressError::Broker(format!("broker thread: {e}")))?;
        Ok(Self {
            inner: Arc::new(BrokerInner {
                addr: local,
                token,
                shared,
                stop,
                accept_thread: Mutex::new(Some(handle)),
            }),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.inner.addr
    }

    /// Loopback proxy URL with the per-run Basic credential token.
    pub fn proxy_url(&self) -> String {
        format!(
            "http://{PROXY_USER}:{}@{}",
            self.inner.token, self.inner.addr
        )
    }

    /// Proxy URL for another host (Docker exec backend hook, W5-16): same
    /// port/token, caller-provided hostname or gateway IP.
    pub fn proxy_url_for(&self, host: &str) -> String {
        format!(
            "http://{PROXY_USER}:{}@{}:{}",
            self.inner.token,
            host,
            self.inner.addr.port()
        )
    }

    /// Proxy environment variables pointing at the loopback listener.
    pub fn proxy_env(&self) -> Vec<(String, String)> {
        self.proxy_env_for(&self.inner.addr.ip().to_string())
    }

    /// Proxy environment variables pointing at `host` for the same port/token.
    pub fn proxy_env_for(&self, host: &str) -> Vec<(String, String)> {
        let url = format!(
            "http://{PROXY_USER}:{}@{}:{}",
            self.inner.token,
            host,
            self.inner.addr.port()
        );
        let mut env = Vec::new();
        for key in [
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "http_proxy",
            "https_proxy",
            "all_proxy",
        ] {
            env.push((key.to_string(), url.clone()));
        }
        env.push(("NO_PROXY".to_string(), String::new()));
        env.push(("no_proxy".to_string(), String::new()));
        env
    }

    pub fn stop(&self) {
        self.inner.stop.store(true, Ordering::SeqCst);
    }

    /// Snapshot of pinned addresses (diagnostics/tests).
    pub fn pinned_addresses(&self, host: &str) -> Option<Vec<std::net::IpAddr>> {
        self.inner.shared.pinner.cached(host)
    }

    pub fn allowed_host(&self, host: &str) -> bool {
        host_allowed(&self.inner.shared.config.allowed_hosts, host)
    }
}
