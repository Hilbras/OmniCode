//! Shared daemon state: auth, admission policy, bound addresses and shutdown.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use omnicode_config::DaemonSection;

use crate::admission::RateLimiter;
use crate::auth::Auth;
use crate::error::DaemonError;
use crate::service::SessionService;
use crate::service::terminals::TerminalService;
use crate::shutdown::Shutdown;
use crate::web::WebAssets;

/// In-flight managed-account device login (one at a time per daemon).
#[derive(Debug, Clone)]
pub struct AccountLoginState {
    pub login_id: String,
    pub status: String,
    pub user_code: Option<String>,
    pub verification_uri: Option<String>,
    pub verification_uri_complete: Option<String>,
    pub expires_in: Option<u64>,
    pub error: Option<String>,
}

/// Runtime state shared by every route, extractor and middleware.
pub struct DaemonState {
    pub home: PathBuf,
    pub config: DaemonSection,
    pub auth: Auth,
    pub rate_limiter: RateLimiter,
    pub shutdown: Shutdown,
    pub sessions: Arc<SessionService>,
    pub terminals: Arc<TerminalService>,
    pub allowed_hosts: Vec<String>,
    pub allowed_origins: Vec<String>,
    pub max_body_bytes: usize,
    pub http_addr: SocketAddr,
    pub socket_path: Option<PathBuf>,
    pub token_file: PathBuf,
    pub started_at_ms: i64,
    pub web_assets: Option<Arc<WebAssets>>,
    pub account_login: std::sync::Mutex<Option<AccountLoginState>>,
}

impl std::fmt::Debug for DaemonState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DaemonState")
            .field("home", &self.home)
            .field("http_addr", &self.http_addr)
            .field("socket_path", &self.socket_path)
            .field("auth", &self.auth)
            .finish()
    }
}

impl DaemonState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        home: PathBuf,
        config: DaemonSection,
        token: String,
        password: Option<String>,
        http_addr: SocketAddr,
        socket_path: Option<PathBuf>,
        token_file: PathBuf,
        started_at_ms: i64,
        feed_capacity: Option<usize>,
        web_dir: Option<PathBuf>,
    ) -> Result<Self, DaemonError> {
        if config.max_body_bytes == 0 {
            return Err(DaemonError::Config(
                "daemon max_body_bytes must be greater than 0".into(),
            ));
        }
        let allowed_hosts = allowed_hosts(&config, http_addr);
        let allowed_origins = allowed_origins(&config, http_addr);
        let sessions = Arc::new(SessionService::with_feed_capacity(&home, feed_capacity)?);
        let web_assets = web_dir
            .map(|dir| WebAssets::new(dir).map(Arc::new))
            .transpose()?;
        Ok(Self {
            home,
            auth: Auth::new(token, password),
            rate_limiter: RateLimiter::new(config.rate_limit_per_second, config.rate_limit_burst),
            shutdown: Shutdown::new(),
            sessions,
            terminals: Arc::new(TerminalService::new()),
            allowed_hosts,
            allowed_origins,
            max_body_bytes: config.max_body_bytes,
            http_addr,
            socket_path,
            token_file,
            config,
            started_at_ms,
            web_assets,
            account_login: std::sync::Mutex::new(None),
        })
    }
}

fn allowed_hosts(config: &DaemonSection, http_addr: SocketAddr) -> Vec<String> {
    let port = http_addr.port();
    let mut hosts = vec![
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
    ];
    let host = config.host.trim().to_ascii_lowercase();
    if !host.is_empty()
        && host != "127.0.0.1"
        && host != "localhost"
        && host != "::1"
        && host != "[::1]"
        && host != "0.0.0.0"
    {
        hosts.push(format!("{host}:{port}"));
    }
    for extra in &config.allowed_hosts {
        let extra = extra.trim().to_ascii_lowercase();
        if !extra.is_empty() {
            hosts.push(extra);
        }
    }
    hosts.sort();
    hosts.dedup();
    hosts
}

fn allowed_origins(config: &DaemonSection, http_addr: SocketAddr) -> Vec<String> {
    let port = http_addr.port();
    let mut origins = vec![
        format!("http://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
        format!("http://[::1]:{port}"),
    ];
    for extra in &config.allowed_origins {
        let extra = extra.trim().to_string();
        if !extra.is_empty() {
            origins.push(extra);
        }
    }
    origins.sort();
    origins.dedup();
    origins
}

/// Create a state directory with owner-only permissions (`0700` on Unix).
pub fn ensure_private_dir(path: &Path) -> Result<(), DaemonError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)?;
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(path)?;
    Ok(())
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
