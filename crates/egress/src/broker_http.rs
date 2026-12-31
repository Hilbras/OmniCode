//! Broker HTTP forwarding and CONNECT tunneling.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::time::Duration;

use reqwest::Url;

use crate::broker::host_allowed;
use crate::broker_request::{ParsedRequest, ProxyError, read_request};
use crate::broker_server::BrokerShared;
use crate::dns::normalize_host;
use crate::policy::EgressError;

pub(crate) fn handle_connection(mut stream: TcpStream, shared: &BrokerShared) {
    let _ = stream.set_read_timeout(Some(
        shared.config.connect_timeout.max(Duration::from_secs(5)),
    ));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
    let result = handle_connection_inner(&mut stream, shared);
    if let Err(error) = result {
        error.write_to(&mut stream);
    }
}

fn handle_connection_inner(
    stream: &mut TcpStream,
    shared: &BrokerShared,
) -> Result<(), ProxyError> {
    let request = read_request(stream, shared.config.max_body_bytes)?;
    if !shared.authorize(&request.headers) {
        return Err(ProxyError::unauthorized());
    }
    if request.method.eq_ignore_ascii_case("CONNECT") {
        handle_connect(stream, &request, shared)
    } else {
        handle_http(stream, &request, shared)
    }
}

fn map_pin_error(error: EgressError) -> ProxyError {
    match error {
        EgressError::PrivateNetwork(detail) => ProxyError::new(
            403,
            "Forbidden",
            format!("upstream target is not allowed (private network): {detail}"),
        ),
        EgressError::Unresolved(host) => {
            ProxyError::bad_gateway(format!("could not resolve upstream host {host}"))
        }
        EgressError::NoHost(host) => {
            ProxyError::bad_request(format!("upstream target has no host: {host}"))
        }
        other => ProxyError::bad_gateway(other.to_string()),
    }
}

fn connect_pinned(addrs: &[SocketAddr], timeout: Duration) -> Result<TcpStream, ProxyError> {
    let mut last = "no pinned addresses".to_string();
    for addr in addrs {
        match TcpStream::connect_timeout(addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = format!("{addr}: {error}"),
        }
    }
    Err(ProxyError::bad_gateway(format!(
        "upstream connect failed: {last}"
    )))
}

fn handle_http(
    stream: &mut TcpStream,
    request: &ParsedRequest,
    shared: &BrokerShared,
) -> Result<(), ProxyError> {
    let url = Url::parse(&request.target)
        .map_err(|e| ProxyError::bad_request(format!("invalid proxy target URL: {e}")))?;
    if url.scheme() != "http" {
        return Err(ProxyError::bad_request(
            "proxy accepts absolute http:// URLs; use CONNECT for https",
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ProxyError::bad_request(
            "credentials in the target URL are not allowed",
        ));
    }
    let host = url
        .host_str()
        .map(normalize_host)
        .ok_or_else(|| ProxyError::bad_request("target URL has no host"))?;
    if !host_allowed(&shared.config.allowed_hosts, &host) {
        return Err(ProxyError::forbidden(&host, &shared.config.allowed_hosts));
    }
    // Plaintext http must never carry injected credentials for a host that
    // has one configured: require CONNECT (https) instead of downgrading.
    if shared
        .config
        .credentials
        .iter()
        .any(|credential| host_allowed(std::slice::from_ref(&credential.host), &host))
    {
        return Err(ProxyError::bad_request(format!(
            "refusing plaintext http request for credential host {host}; use CONNECT (https)"
        )));
    }
    let port = url.port().unwrap_or(80);
    let pinned = shared.pinner.pin(&host, port).map_err(map_pin_error)?;
    let mut upstream = connect_pinned(&pinned, shared.config.connect_timeout)?;
    let _ = upstream.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = upstream.set_write_timeout(Some(Duration::from_secs(30)));
    let outgoing = build_upstream_request(request, &url, &host, port, shared);
    upstream
        .write_all(&outgoing)
        .map_err(|e| ProxyError::bad_gateway(format!("send upstream: {e}")))?;
    let _ = upstream.flush();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        match upstream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                if stream.write_all(&buffer[..read]).is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Write);
    Ok(())
}

fn build_upstream_request(
    request: &ParsedRequest,
    url: &Url,
    host: &str,
    port: u16,
    shared: &BrokerShared,
) -> Vec<u8> {
    let mut path = url.path().to_string();
    if path.is_empty() {
        path.push('/');
    }
    if let Some(query) = url.query() {
        path.push('?');
        path.push_str(query);
    }
    let mut connection_tokens: Vec<String> = Vec::new();
    for (name, value) in &request.headers {
        if name.eq_ignore_ascii_case("connection") {
            for token in value.split(',') {
                let token = token.trim().to_ascii_lowercase();
                if !token.is_empty() {
                    connection_tokens.push(token);
                }
            }
        }
    }
    let mut injected: Vec<(String, String)> = Vec::new();
    for credential in &shared.config.credentials {
        if !host_allowed(std::slice::from_ref(&credential.host), host) {
            continue;
        }
        if let Some(existing) = injected
            .iter_mut()
            .find(|(name, _)| name.eq_ignore_ascii_case(&credential.header))
        {
            existing.1 = credential.value.clone();
        } else {
            injected.push((credential.header.clone(), credential.value.clone()));
        }
    }
    let skip_header = |name: &str| {
        let lower = name.to_ascii_lowercase();
        matches!(
            lower.as_str(),
            "proxy-authorization"
                | "proxy-connection"
                | "connection"
                | "keep-alive"
                | "te"
                | "trailer"
                | "upgrade"
                | "host"
                | "content-length"
        ) || connection_tokens.contains(&lower)
            || injected
                .iter()
                .any(|(injected_name, _)| injected_name.eq_ignore_ascii_case(name))
    };
    let mut out = Vec::new();
    out.extend_from_slice(format!("{} {} HTTP/1.1\r\n", request.method, path).as_bytes());
    let authority_host = url.host_str().unwrap_or(host);
    let host_header = if port == 80 {
        authority_host.to_string()
    } else {
        format!("{authority_host}:{port}")
    };
    out.extend_from_slice(format!("Host: {host_header}\r\n").as_bytes());
    let had_content_length = request
        .headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-length"));
    for (name, value) in &request.headers {
        if skip_header(name) {
            continue;
        }
        out.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
    }
    for (name, value) in &injected {
        out.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
    }
    if !request.body.is_empty() || had_content_length {
        out.extend_from_slice(format!("Content-Length: {}\r\n", request.body.len()).as_bytes());
    }
    out.extend_from_slice(b"Connection: close\r\n\r\n");
    out.extend_from_slice(&request.body);
    out
}

fn parse_connect_target(target: &str) -> Result<(String, u16), ProxyError> {
    if target.is_empty()
        || target.contains('/')
        || target.contains('@')
        || target.chars().any(char::is_whitespace)
    {
        return Err(ProxyError::bad_request("invalid CONNECT target"));
    }
    if let Some(rest) = target.strip_prefix('[') {
        let Some((host, after)) = rest.split_once(']') else {
            return Err(ProxyError::bad_request("invalid IPv6 CONNECT target"));
        };
        let port = if after.is_empty() {
            443
        } else if let Some(port) = after.strip_prefix(':') {
            port.parse::<u16>()
                .map_err(|_| ProxyError::bad_request("invalid CONNECT port"))?
        } else {
            return Err(ProxyError::bad_request("invalid CONNECT target"));
        };
        return Ok((host.to_string(), port));
    }
    if let Some((host, port)) = target.rsplit_once(':') {
        if host.is_empty() || host.contains(':') {
            return Err(ProxyError::bad_request("invalid CONNECT target"));
        }
        let port = port
            .parse::<u16>()
            .map_err(|_| ProxyError::bad_request("invalid CONNECT port"))?;
        return Ok((host.to_string(), port));
    }
    Ok((target.to_string(), 443))
}

fn handle_connect(
    stream: &mut TcpStream,
    request: &ParsedRequest,
    shared: &BrokerShared,
) -> Result<(), ProxyError> {
    let (host, port) = parse_connect_target(&request.target)?;
    let host = normalize_host(&host);
    if !host_allowed(&shared.config.allowed_hosts, &host) {
        return Err(ProxyError::forbidden(&host, &shared.config.allowed_hosts));
    }
    let pinned = shared.pinner.pin(&host, port).map_err(map_pin_error)?;
    let upstream = connect_pinned(&pinned, shared.config.connect_timeout)?;
    stream
        .write_all(b"HTTP/1.1 200 Connection Established\r\nProxy-Agent: omnicode-egress\r\n\r\n")
        .map_err(|e| ProxyError::bad_gateway(format!("CONNECT response: {e}")))?;
    let _ = stream.flush();
    tunnel(stream, upstream);
    Ok(())
}

fn tunnel(client: &mut TcpStream, upstream: TcpStream) {
    let _ = client.set_read_timeout(None);
    let _ = client.set_write_timeout(None);
    let Ok(mut client_reader) = client.try_clone() else {
        return;
    };
    let Ok(mut upstream_writer) = upstream.try_clone() else {
        return;
    };
    let mut upstream_reader = upstream;
    let forward = std::thread::spawn(move || {
        let _ = std::io::copy(&mut client_reader, &mut upstream_writer);
        let _ = upstream_writer.shutdown(Shutdown::Write);
    });
    let _ = std::io::copy(&mut upstream_reader, client);
    let _ = client.shutdown(Shutdown::Write);
    let _ = forward.join();
}
