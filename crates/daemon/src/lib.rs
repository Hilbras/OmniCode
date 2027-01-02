//! OmniCode local daemon: axum server over UDS + loopback, per-start bearer
//! auth, admission middleware, structured error envelope and graceful shutdown
//! (spec 0025a).

pub mod admission;
pub mod asyncapi;
pub mod auth;
pub mod contract;
pub mod envelope;
pub mod error;
pub mod event_models;
pub mod feed;
pub mod fs_models;
pub mod identity;
pub mod instance;
pub mod mcp_models;
pub mod models;
pub mod openapi;
pub mod openapi_routes;
pub mod openapi_routes_actions;
pub mod openapi_routes_parity;
pub mod openapi_routes_plugins;
pub mod openapi_routes_settings;
pub mod openapi_routes_surfaces;
pub mod openapi_routes_terminals;
pub mod routes;
pub mod schema;
pub mod service;
pub mod settings_models;
pub mod shutdown;
pub mod state;
pub mod terminal_models;
pub mod typescript;
pub mod view_models;
pub mod web;

pub use auth::{Auth, ClientIdentity, ClientUiMode, Grant};
pub use error::{ApiError, ApiErrorCode, DaemonError};
pub use feed::{EventFeed, SubscriberOverflowError};
pub use state::DaemonState;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use omnicode_config::DaemonSection;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::auth::TOKEN_FILE;
use crate::instance::{InstanceInfo, InstanceLock};
use crate::shutdown::Shutdown;
use crate::state::{ensure_private_dir, now_ms};

/// Options for starting the daemon.
#[derive(Debug, Clone)]
pub struct DaemonOptions {
    pub home: PathBuf,
    pub config: DaemonSection,
    /// Explicit token override (tests); otherwise a random per-start token.
    pub token: Option<String>,
    /// Password override; default reads `OMNICODE_PASSWORD`.
    pub password: Option<String>,
    /// Token file path override; default `<home>/daemon.token`.
    pub token_file: Option<PathBuf>,
    /// Per-connection event queue capacity override (tests); default 4,096.
    pub feed_capacity: Option<usize>,
    /// Built SPA directory to serve at `/` (same-origin browser UI).
    pub web_dir: Option<PathBuf>,
}

impl DaemonOptions {
    pub fn new(home: impl Into<PathBuf>) -> Self {
        Self {
            home: home.into(),
            config: DaemonSection::default(),
            token: None,
            password: None,
            token_file: None,
            feed_capacity: None,
            web_dir: None,
        }
    }

    /// Shrink the per-connection event queue (slow-subscriber tests).
    pub fn with_feed_capacity(mut self, capacity: usize) -> Self {
        self.feed_capacity = Some(capacity);
        self
    }

    pub fn with_config(mut self, config: DaemonSection) -> Self {
        self.config = config;
        self
    }

    pub fn with_token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    pub fn with_password(mut self, password: Option<String>) -> Self {
        self.password = password;
        self
    }

    pub fn with_token_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.token_file = Some(path.into());
        self
    }

    /// Serve a built SPA directory from the daemon root.
    pub fn with_web_dir(mut self, web_dir: impl Into<PathBuf>) -> Self {
        self.web_dir = Some(web_dir.into());
        self
    }
}

/// A running daemon with its bound addresses and shutdown handle.
pub struct RunningDaemon {
    http_addr: SocketAddr,
    socket_path: Option<PathBuf>,
    token_file: PathBuf,
    token: String,
    shutdown: Shutdown,
    state: Arc<DaemonState>,
    join: Option<JoinHandle<Result<(), DaemonError>>>,
}

impl std::fmt::Debug for RunningDaemon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunningDaemon")
            .field("http_addr", &self.http_addr)
            .field("socket_path", &self.socket_path)
            .field("token_file", &self.token_file)
            .finish()
    }
}

impl RunningDaemon {
    pub fn http_addr(&self) -> SocketAddr {
        self.http_addr
    }

    pub fn http_url(&self) -> String {
        format!("http://{}", self.http_addr)
    }

    /// Browser bootstrap URL with the per-start token in the URL fragment.
    pub fn bootstrap_url(&self) -> String {
        format!("http://{}/#token={}", self.http_addr, self.token)
    }

    pub fn socket_path(&self) -> Option<&Path> {
        self.socket_path.as_deref()
    }

    pub fn token_file(&self) -> &Path {
        &self.token_file
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// Shared daemon state (services, broker, shutdown) for embedders/tests.
    pub fn state(&self) -> Arc<DaemonState> {
        self.state.clone()
    }

    /// Ask the listeners to shut down gracefully.
    pub fn trigger_shutdown(&self) {
        self.shutdown.trigger();
    }

    /// Trigger shutdown and wait for both listeners to finish.
    pub async fn shutdown(mut self) -> Result<(), DaemonError> {
        self.shutdown.trigger();
        self.join().await
    }

    /// Wait until the daemon stops (shutdown endpoint, trigger or signal).
    pub async fn wait(mut self) -> Result<(), DaemonError> {
        self.join().await
    }

    /// Wait for the daemon to stop or for SIGINT/SIGTERM, then shut down.
    pub async fn wait_with_signals(mut self) -> Result<(), DaemonError> {
        let mut join = self
            .join
            .take()
            .ok_or_else(|| DaemonError::Join("daemon already awaited".into()))?;
        tokio::select! {
            result = &mut join => finish_join(result),
            _ = wait_for_signal() => {
                self.shutdown.trigger();
                finish_join(join.await)
            }
        }
    }

    async fn join(&mut self) -> Result<(), DaemonError> {
        let join = self
            .join
            .take()
            .ok_or_else(|| DaemonError::Join("daemon already awaited".into()))?;
        finish_join(join.await)
    }
}

impl Drop for RunningDaemon {
    fn drop(&mut self) {
        self.shutdown.trigger();
    }
}

fn finish_join(
    result: Result<Result<(), DaemonError>, tokio::task::JoinError>,
) -> Result<(), DaemonError> {
    match result {
        Ok(inner) => inner,
        Err(error) => Err(DaemonError::Join(error.to_string())),
    }
}

async fn wait_for_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate = match signal(SignalKind::terminate()) {
            Ok(signal) => signal,
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
                return;
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// Start the daemon: single-instance lock, token file (0600), UDS (0600) +
/// loopback HTTP listeners, admission layers and graceful shutdown.
pub async fn start(options: DaemonOptions) -> Result<RunningDaemon, DaemonError> {
    let DaemonOptions {
        home,
        config,
        token,
        password,
        token_file,
        feed_capacity,
        web_dir,
    } = options;
    if config.host.trim().is_empty() {
        return Err(DaemonError::Config(
            "daemon host must not be empty".to_string(),
        ));
    }
    ensure_private_dir(&home)?;
    let lock = InstanceLock::acquire(&home)?;
    let token = match token {
        Some(token) => token,
        None => auth::generate_token().map_err(DaemonError::Internal)?,
    };
    let token_file = token_file.unwrap_or_else(|| home.join(TOKEN_FILE));
    auth::write_token_file(&token_file, &token)?;
    let password = password.or_else(|| {
        std::env::var("OMNICODE_PASSWORD")
            .ok()
            .filter(|value| !value.is_empty())
    });

    let bind_addr = format!("{}:{}", config.host.trim(), config.port);
    let tcp = TcpListener::bind(&bind_addr)
        .await
        .map_err(|error| DaemonError::Config(format!("bind {bind_addr}: {error}")))?;
    let http_addr = tcp.local_addr()?;

    #[cfg(unix)]
    let (uds_listener, socket_path) = {
        let path = instance::resolve_socket_path(&home, config.socket.as_deref());
        if let Some(parent) = path.parent() {
            ensure_private_dir(parent)?;
        }
        if path.exists() {
            let meta = std::fs::symlink_metadata(&path)?;
            if meta.is_dir() {
                return Err(DaemonError::Config(format!(
                    "socket path {} is a directory",
                    path.display()
                )));
            }
            std::fs::remove_file(&path)?;
        }
        let listener = tokio::net::UnixListener::bind(&path)?;
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        (Some(listener), Some(path))
    };
    #[cfg(not(unix))]
    let (uds_listener, socket_path) = (None, None);

    let started_at_ms = now_ms();
    let state = Arc::new(DaemonState::new(
        home,
        config,
        token.clone(),
        password,
        http_addr,
        socket_path.clone(),
        token_file.clone(),
        started_at_ms,
        feed_capacity,
        web_dir,
    )?);
    let info = InstanceInfo {
        pid: std::process::id(),
        http: format!("http://{http_addr}"),
        socket: socket_path.as_ref().map(|path| path.display().to_string()),
        started_at_ms,
    };
    lock.write_info(&info)?;

    let router = routes::router(state.clone());
    let shutdown = state.shutdown.clone();
    let task_socket = socket_path.clone();
    let task_token_file = token_file.clone();
    let join = tokio::spawn(async move {
        let _lock = lock;
        let result = serve_all(tcp, uds_listener, router, shutdown).await;
        if let Some(path) = &task_socket {
            let _ = std::fs::remove_file(path);
        }
        let _ = std::fs::remove_file(&task_token_file);
        result
    });

    Ok(RunningDaemon {
        http_addr,
        socket_path,
        token_file,
        token,
        shutdown: state.shutdown.clone(),
        state,
        join: Some(join),
    })
}

#[cfg(unix)]
async fn serve_all(
    tcp: TcpListener,
    uds: Option<tokio::net::UnixListener>,
    router: axum::Router,
    shutdown: Shutdown,
) -> Result<(), DaemonError> {
    let tcp_wait = shutdown.clone();
    let tcp = axum::serve(tcp, router.clone()).with_graceful_shutdown(async move {
        tcp_wait.wait().await;
    });
    if let Some(uds) = uds {
        let uds_wait = shutdown.clone();
        let uds =
            axum::serve(uds, router).with_graceful_shutdown(async move { uds_wait.wait().await });
        let (tcp_result, uds_result) = tokio::join!(tcp, uds);
        tcp_result?;
        uds_result?;
    } else {
        tcp.await?;
    }
    Ok(())
}

#[cfg(not(unix))]
async fn serve_all(
    tcp: TcpListener,
    _uds: Option<()>,
    router: axum::Router,
    shutdown: Shutdown,
) -> Result<(), DaemonError> {
    let tcp_wait = shutdown.clone();
    let tcp = axum::serve(tcp, router).with_graceful_shutdown(async move {
        tcp_wait.wait().await;
    });
    tcp.await?;
    Ok(())
}
