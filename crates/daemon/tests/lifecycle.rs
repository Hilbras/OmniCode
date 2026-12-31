//! Lifecycle tests: TCP + UDS listeners, private files, single-instance lock,
//! graceful shutdown and socket/pid/token cleanup.

mod common;

use std::time::Duration;

#[cfg(unix)]
use common::send_uds;
use common::{
    HttpRequest, TestDaemon, assert_error, assert_ok, exchange, get, send, start_daemon,
    start_with, wait_shutdown,
};
use omnicode_daemon::{DaemonError, DaemonOptions};
use tokio::net::TcpStream;

#[tokio::test]
async fn tcp_and_uds_serve_the_same_api_and_files_are_private() {
    let td = start_daemon().await;
    let home = td.home_dir();
    assert!(home.is_dir());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mode = |path: &std::path::Path| {
            std::fs::metadata(path)
                .unwrap_or_else(|error| panic!("metadata {}: {error}", path.display()))
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode(&home), 0o700, "home directory must be 0700");

        let token_file = td.daemon.token_file().to_path_buf();
        assert_eq!(mode(&token_file), 0o600, "token file must be 0600");
        let token_text = std::fs::read_to_string(&token_file).expect("token file");
        assert_eq!(token_text, td.token());
        assert_eq!(token_text.len(), 64);
        assert!(token_text.bytes().all(|b| b.is_ascii_hexdigit()));

        let socket = td.daemon.socket_path().expect("socket path").to_path_buf();
        assert_eq!(mode(&socket), 0o600, "socket must be 0600");

        let pid_path = home.join("daemon.pid");
        assert_eq!(mode(&pid_path), 0o600, "pid file must be 0600");
        let info = omnicode_daemon::instance::read_instance_info(&pid_path).expect("pid info");
        assert_eq!(info.pid, std::process::id());
        assert_eq!(info.http, td.daemon.http_url());
        assert_eq!(
            info.socket.as_deref(),
            Some(socket.display().to_string().as_str())
        );
        assert!(info.started_at_ms > 0);
    }

    // TCP health + UDS health return the same envelope data.
    let tcp_health = assert_ok(&get(&td, "/healthz").await, 200);
    assert_eq!(tcp_health["status"], "ok");
    assert_eq!(tcp_health["service"], "omnicode-daemon");

    #[cfg(unix)]
    {
        let uds_health = assert_ok(
            &send_uds(&td, HttpRequest::new("GET", "/api/v1/health")).await,
            200,
        );
        assert_eq!(uds_health["status"], "ok");

        let uds_meta = assert_ok(
            &send_uds(
                &td,
                HttpRequest::new("GET", "/api/v1/meta").bearer(td.token()),
            )
            .await,
            200,
        );
        let tcp_meta = assert_ok(
            &send(
                &td,
                HttpRequest::new("GET", "/api/v1/meta").bearer(td.token()),
            )
            .await,
            200,
        );
        assert_eq!(uds_meta["home"], tcp_meta["home"]);
        assert_eq!(uds_meta["grant"], "admin");
        assert_eq!(tcp_meta["grant"], "admin");

        // Admission applies on UDS too: bad Host is rejected.
        let bad_host = send_uds(
            &td,
            HttpRequest::new("GET", "/healthz").header("host", "evil.example"),
        )
        .await;
        assert_error(&bad_host, 403, "host_not_allowed");
    }
}

#[tokio::test]
async fn second_daemon_on_same_home_is_rejected_and_lock_releases_on_shutdown() {
    let td = start_daemon().await;
    let home = td.home_dir();
    let error = omnicode_daemon::start(DaemonOptions::new(&home))
        .await
        .expect_err("second daemon must be rejected");
    match error {
        DaemonError::AlreadyRunning { address, pid } => {
            assert_eq!(address, td.daemon.http_url());
            assert_eq!(pid, std::process::id());
        }
        other => panic!("unexpected error: {other}"),
    }
    // First daemon kept serving.
    assert_ok(&get(&td, "/healthz").await, 200);

    let TestDaemon { daemon, root } = td;
    daemon.trigger_shutdown();
    wait_shutdown(daemon).await.expect("clean shutdown");
    assert!(!home.join("daemon.pid").exists(), "pid file removed");
    assert!(!home.join("daemon.sock").exists(), "socket removed");

    // Lock released: a second daemon can start on the same home.
    let second = omnicode_daemon::start(DaemonOptions::new(&home))
        .await
        .expect("restart after shutdown");
    let second_home = tempfile::tempdir().expect("tmp");
    let probe = TestDaemon {
        daemon: second,
        root: second_home,
    };
    assert_ok(&get(&probe, "/healthz").await, 200);
    #[cfg(unix)]
    assert_ok(
        &send_uds(&probe, HttpRequest::new("GET", "/healthz")).await,
        200,
    );
    probe.daemon.trigger_shutdown();
    wait_shutdown(probe.daemon).await.expect("second shutdown");
    drop(root);
}

#[tokio::test]
async fn shutdown_route_requires_admin_and_stops_listeners_cleanly() {
    let td = start_daemon().await;
    let home = td.home_dir();
    let socket = td.daemon.socket_path().expect("socket path").to_path_buf();
    let token_file = td.daemon.token_file().to_path_buf();
    let addr = td.daemon.http_addr();

    let (_, cookie) = exchange(&td, td.token(), Some("interactive")).await;
    let denied = send(
        &td,
        HttpRequest::new("POST", "/api/v1/shutdown").cookie(&cookie),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");
    assert_ok(&get(&td, "/healthz").await, 200);

    let response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/shutdown").bearer(td.token()),
    )
    .await;
    assert_eq!(assert_ok(&response, 202)["shutting_down"], true);

    let TestDaemon { daemon, root } = td;
    wait_shutdown(daemon).await.expect("shutdown cleanly");

    assert!(!socket.exists(), "socket file removed after shutdown");
    assert!(!home.join("daemon.pid").exists(), "pid file removed");
    assert!(!token_file.exists(), "per-start token file removed");
    assert!(
        TcpStream::connect(addr).await.is_err(),
        "TCP listener must be closed"
    );
    #[cfg(unix)]
    assert!(
        tokio::net::UnixStream::connect(&socket).await.is_err(),
        "UDS listener must be closed"
    );
    drop(root);
}

#[tokio::test]
async fn wait_with_signals_returns_after_remote_shutdown() {
    let td = start_daemon().await;
    let response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/shutdown").bearer(td.token()),
    )
    .await;
    assert_ok(&response, 202);
    let TestDaemon {
        daemon,
        root: _root,
    } = td;
    let result = tokio::time::timeout(Duration::from_secs(5), daemon.wait_with_signals()).await;
    assert!(result.is_ok(), "wait_with_signals timed out");
    result.expect("timeout").expect("clean exit");
}

#[tokio::test]
async fn configured_socket_path_and_allowed_hosts_are_honored() {
    let td = start_with(|options| {
        options.config.socket = Some("custom.sock".to_string());
        options.config.allowed_hosts = vec!["omnicode.test:443".to_string()];
    })
    .await;
    let socket = td.home_dir().join("custom.sock");
    assert_eq!(td.daemon.socket_path(), Some(socket.as_path()));
    assert!(socket.exists());
    #[cfg(unix)]
    assert_ok(
        &send_uds(&td, HttpRequest::new("GET", "/healthz")).await,
        200,
    );
    let response = send(
        &td,
        HttpRequest::new("GET", "/healthz").header("host", "omnicode.test:443"),
    )
    .await;
    assert_ok(&response, 200);
    let _ = td;
}
