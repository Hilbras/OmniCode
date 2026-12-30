//! Egress broker tests against local mock upstreams (spec 0031c).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use omnicode_egress::{BrokerConfig, BrokerCredential, RunningBroker, host_allowed};

struct Upstream {
    addr: SocketAddr,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Upstream {
    fn start(body: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let requests_clone = requests.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = stop.clone();
        let handle = thread::spawn(move || {
            while !stop_clone.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut buf = Vec::new();
                        let mut chunk = [0u8; 4096];
                        while let Ok(n) = stream.read(&mut chunk) {
                            if n == 0 {
                                break;
                            }
                            buf.extend_from_slice(&chunk[..n]);
                            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                let head = String::from_utf8_lossy(&buf[..pos + 4]).to_lowercase();
                                let cl = head
                                    .lines()
                                    .find_map(|l| {
                                        l.strip_prefix("content-length:")
                                            .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                                    })
                                    .unwrap_or(0);
                                if buf.len() >= pos + 4 + cl {
                                    break;
                                }
                            }
                        }
                        let text = String::from_utf8_lossy(&buf).to_string();
                        let request = text
                            .lines()
                            .next()
                            .unwrap_or("")
                            .split_whitespace()
                            .nth(1)
                            .unwrap_or("/")
                            .to_string();
                        requests_clone.lock().unwrap().push(text);
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}{}",
                            body.len() + request.len(),
                            body,
                            request
                        );
                        let _ = stream.write_all(response.as_bytes());
                        let _ = stream.flush();
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            requests,
            stop,
            handle: Some(handle),
        }
    }

    fn last_request(&self) -> String {
        self.requests
            .lock()
            .unwrap()
            .last()
            .cloned()
            .unwrap_or_default()
    }
}

impl Drop for Upstream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn token_from_proxy_url(broker: &RunningBroker) -> String {
    let url = broker.proxy_url();
    assert!(url.starts_with("http://omnicode:"), "{url}");
    url["http://omnicode:".len()..]
        .split('@')
        .next()
        .unwrap()
        .to_string()
}

fn auth_header(broker: &RunningBroker) -> String {
    let token = token_from_proxy_url(broker);
    format!(
        "Proxy-Authorization: Basic {}\r\n",
        base64_encode(format!("omnicode:{token}").as_bytes())
    )
}

fn send_raw(broker: &RunningBroker, request: &str) -> String {
    let mut stream = TcpStream::connect(broker.addr()).unwrap();
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    response
}

#[test]
fn rejects_missing_or_wrong_proxy_token() {
    let broker = RunningBroker::start(BrokerConfig::local(vec!["127.0.0.1".into()])).unwrap();
    let no_auth = send_raw(
        &broker,
        "GET http://127.0.0.1:9/x HTTP/1.1\r\nHost: 127.0.0.1:9\r\nConnection: close\r\n\r\n",
    );
    assert!(no_auth.starts_with("HTTP/1.1 407"), "{no_auth}");
    assert!(no_auth.contains("Proxy-Authenticate: Basic"), "{no_auth}");
    let wrong = send_raw(
        &broker,
        "GET http://127.0.0.1:9/x HTTP/1.1\r\nHost: 127.0.0.1:9\r\nProxy-Authorization: Bearer nope\r\nConnection: close\r\n\r\n",
    );
    assert!(wrong.starts_with("HTTP/1.1 407"), "{wrong}");
    assert!(!no_auth.contains(&token_from_proxy_url(&broker)));
}

#[test]
fn forwards_allowed_host_and_injects_credential_without_leaking() {
    let upstream = Upstream::start("UPSTREAM_OK:");
    let broker = RunningBroker::start(
        BrokerConfig::local(vec!["127.0.0.1".into()])
            .with_credential(BrokerCredential::new(
                "127.0.0.1",
                "authorization",
                "Bearer TOP-SECRET-KEY",
            ))
            .with_credential(BrokerCredential::new(
                "other.example",
                "authorization",
                "Bearer OTHER-SECRET",
            )),
    )
    .unwrap();
    assert!(!broker.proxy_url().contains("TOP-SECRET-KEY"));
    let debug = format!("{broker:?}");
    assert!(!debug.contains(&token_from_proxy_url(&broker)));
    let config_debug = format!(
        "{:?}",
        BrokerConfig::local(vec!["x.test".into()]).with_credential(BrokerCredential::new(
            "x.test",
            "authorization",
            "Bearer HIDDEN"
        ))
    );
    assert!(!config_debug.contains("Bearer HIDDEN"));
    assert!(config_debug.contains("<redacted>"));

    let request = format!(
        "GET http://{}/hello?x=1 HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer client-dummy\r\n{}Connection: close\r\n\r\n",
        upstream.addr,
        upstream.addr,
        auth_header(&broker)
    );
    let response = send_raw(&broker, &request);
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(response.ends_with("UPSTREAM_OK:/hello?x=1"), "{response}");
    let seen = upstream.last_request();
    let lower = seen.to_lowercase();
    assert!(
        lower.contains("authorization: bearer top-secret-key"),
        "{seen}"
    );
    assert!(!lower.contains("client-dummy"), "{seen}");
    assert!(!lower.contains("other-secret"), "{seen}");
    assert!(!lower.contains("proxy-authorization"), "{seen}");
    assert!(seen.starts_with("GET /hello?x=1 HTTP/1.1"), "{seen}");

    // POST body is forwarded with Content-Length.
    let body = "{\"a\":1}";
    let request = format!(
        "POST http://{}/post HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n{}",
        upstream.addr,
        upstream.addr,
        body.len(),
        auth_header(&broker),
        body
    );
    let response = send_raw(&broker, &request);
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    let seen = upstream.last_request();
    assert!(seen.contains(body), "{seen}");
    assert!(seen.contains("Content-Length: 7"), "{seen}");
}

#[test]
fn denies_disallowed_host_with_old_copy() {
    let broker = RunningBroker::start(BrokerConfig::local(vec!["127.0.0.1".into()])).unwrap();
    let request = format!(
        "GET http://127.0.0.2:9/x HTTP/1.1\r\nHost: 127.0.0.2:9\r\n{}Connection: close\r\n\r\n",
        auth_header(&broker)
    );
    let response = send_raw(&broker, &request);
    assert!(response.starts_with("HTTP/1.1 403 Forbidden"), "{response}");
    assert!(response.contains("127.0.0.2"), "{response}");
    assert!(response.contains("allowed hosts: 127.0.0.1"), "{response}");
    assert!(response.contains("Command not run:"), "{response}");
    assert!(response.contains("127.0.0.1"), "{response}");
    assert!(
        host_allowed(&["*.example.com".into()], "api.example.com")
            && !host_allowed(&["*.example.com".into()], "example.com")
            && !host_allowed(&["*.example.com".into()], "evil-example.com")
    );
}

#[test]
fn connect_tunnels_allowed_host_and_denies_unlisted() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let echo_addr = listener.local_addr().unwrap();
    let echo_stop = Arc::new(AtomicBool::new(false));
    let stop_clone = echo_stop.clone();
    let echo = thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        while !stop_clone.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut buf = [0u8; 64];
                    if let Ok(n) = stream.read(&mut buf) {
                        let _ = stream.write_all(&buf[..n]);
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });
    let broker = RunningBroker::start(BrokerConfig::local(vec!["127.0.0.1".into()])).unwrap();
    let mut stream = TcpStream::connect(broker.addr()).unwrap();
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let connect = format!(
        "CONNECT {} HTTP/1.1\r\nHost: {}\r\n{}Connection: close\r\n\r\n",
        echo_addr,
        echo_addr,
        auth_header(&broker)
    );
    stream.write_all(connect.as_bytes()).unwrap();
    let mut buf = [0u8; 512];
    let n = stream.read(&mut buf).unwrap();
    let head = String::from_utf8_lossy(&buf[..n]);
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    stream.write_all(b"ping").unwrap();
    let mut reply = [0u8; 4];
    stream.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, b"ping");
    drop(stream);

    let denied = send_raw(
        &broker,
        &format!(
            "CONNECT 127.0.0.2:443 HTTP/1.1\r\nHost: 127.0.0.2:443\r\n{}Connection: close\r\n\r\n",
            auth_header(&broker)
        ),
    );
    assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
    assert!(denied.contains("Command not run:"), "{denied}");
    echo_stop.store(true, Ordering::SeqCst);
    let _ = echo.join();
}

#[test]
fn rejects_private_dns_resolution_and_oversized_bodies() {
    // `localhost` resolves to a loopback address; strict broker policy refuses it.
    let strict = RunningBroker::start(BrokerConfig::new(vec!["localhost".into()])).unwrap();
    let response = send_raw(
        &strict,
        &format!(
            "GET http://localhost:9/x HTTP/1.1\r\nHost: localhost:9\r\n{}Connection: close\r\n\r\n",
            auth_header(&strict)
        ),
    );
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    assert!(response.contains("private network"), "{response}");

    let broker =
        RunningBroker::start(BrokerConfig::local(vec!["127.0.0.1".into()]).with_max_body_bytes(4))
            .unwrap();
    let response = send_raw(
        &broker,
        &format!(
            "POST http://127.0.0.1:9/x HTTP/1.1\r\nHost: 127.0.0.1:9\r\nContent-Length: 10\r\n{}Connection: close\r\n\r\n0123456789",
            auth_header(&broker)
        ),
    );
    assert!(response.starts_with("HTTP/1.1 413"), "{response}");
}

#[test]
fn config_validation_and_loopback_binding() {
    assert!(BrokerConfig::new(Vec::new()).validate_for_test().is_err());
    assert!(
        BrokerConfig::local(vec!["bad host".into()])
            .validate_for_test()
            .is_err()
    );
    assert!(
        BrokerConfig::local(vec!["127.0.0.1".into()])
            .with_credential(BrokerCredential::new("127.0.0.1", "bad header", "v"))
            .validate_for_test()
            .is_err()
    );
    assert!(
        BrokerConfig::local(vec!["127.0.0.1".into()])
            .with_credential(BrokerCredential::new(
                "127.0.0.1",
                "authorization",
                "a\r\nb"
            ))
            .validate_for_test()
            .is_err()
    );
    let non_loopback: SocketAddr = "0.0.0.0:0".parse().unwrap();
    assert!(RunningBroker::start_on(non_loopback, BrokerConfig::local(vec!["x".into()])).is_err());
}
