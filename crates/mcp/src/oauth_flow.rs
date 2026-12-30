//! Interactive OAuth authorization-code + PKCE flow for remote MCP servers
//! (spec 0030b): protected-resource/AS discovery, dynamic client registration,
//! loopback redirect listener, code exchange, 0600 token store persistence,
//! browser open or headless URL printing.

use std::path::PathBuf;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::oauth::{OAuthEntry, OAuthStore, TokenBundle, canonical_server_key};
use crate::oauth_metadata::{
    OAuthMetadata, OAuthRegistration, admit_url, build_authorization_url, discover_metadata,
    post_form_json, register_client,
};
use crate::oauth_token::{now_secs, parse_token_bundle};
use crate::protocol::McpError;

/// Default interactive login timeout (5 minutes).
pub const DEFAULT_LOGIN_TIMEOUT_MS: u64 = 300_000;
const LOOPBACK_READ_LIMIT: usize = 16 * 1024;

/// PKCE verifier/challenge pair (RFC 7636 S256).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkcePair {
    pub verifier: String,
    pub challenge: String,
}

/// OAuth login options.
#[derive(Debug, Clone)]
pub struct OAuthOptions {
    pub store_path: PathBuf,
    pub allow_private_network: bool,
    /// Try to launch the system browser. When false (or launch fails) the URL
    /// is printed to stderr for a headless fallback.
    pub open_browser: bool,
    pub timeout_ms: u64,
}

impl Default for OAuthOptions {
    fn default() -> Self {
        Self {
            store_path: crate::oauth::default_oauth_store_path(),
            allow_private_network: false,
            open_browser: false,
            timeout_ms: DEFAULT_LOGIN_TIMEOUT_MS,
        }
    }
}

fn base64url_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied();
        let b2 = chunk.get(2).copied();
        out.push(TABLE[(b0 >> 2) as usize] as char);
        let idx1 = ((b0 & 0x03) << 4) | (b1.unwrap_or(0) >> 4);
        out.push(TABLE[idx1 as usize] as char);
        if let Some(b1) = b1 {
            let idx2 = ((b1 & 0x0f) << 2) | (b2.unwrap_or(0) >> 6);
            out.push(TABLE[idx2 as usize] as char);
        }
        if let Some(b2) = b2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        }
    }
    out
}

/// S256 PKCE challenge for a verifier.
pub fn pkce_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64url_encode(&digest)
}

fn random_token(bytes: usize) -> crate::Result<String> {
    let mut buffer = vec![0u8; bytes];
    getrandom::getrandom(&mut buffer)
        .map_err(|error| McpError::OAuth(format!("random source failed: {error}")))?;
    Ok(base64url_encode(&buffer))
}

/// Generate a fresh PKCE verifier + S256 challenge.
pub fn generate_pkce() -> crate::Result<PkcePair> {
    let verifier = random_token(32)?;
    let challenge = pkce_challenge(&verifier);
    Ok(PkcePair {
        verifier,
        challenge,
    })
}

/// Generate an opaque OAuth `state` value.
pub fn generate_state() -> crate::Result<String> {
    random_token(16)
}

/// Pending authorization flow holding the bound loopback listener.
pub struct PendingLogin {
    server_url: String,
    authorization_url: String,
    redirect_uri: String,
    state: String,
    metadata: OAuthMetadata,
    registration: OAuthRegistration,
    code_verifier: String,
    listener: TcpListener,
    store_path: PathBuf,
    allow_private_network: bool,
}

impl PendingLogin {
    pub fn authorization_url(&self) -> &str {
        &self.authorization_url
    }

    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    pub fn state(&self) -> &str {
        &self.state
    }

    /// Wait for the loopback redirect, exchange the code (PKCE), save the
    /// token entry to the 0600 store and return the token bundle.
    pub async fn wait(self, timeout_ms: u64) -> crate::Result<TokenBundle> {
        let timeout_ms = timeout_ms.max(1);
        match tokio::time::timeout(Duration::from_millis(timeout_ms), self.wait_inner()).await {
            Ok(result) => result,
            Err(_) => Err(McpError::Timeout(timeout_ms)),
        }
    }

    async fn wait_inner(self) -> crate::Result<TokenBundle> {
        let code = self.accept_callback().await?;
        self.exchange_code(&code).await
    }

    async fn accept_callback(&self) -> crate::Result<String> {
        loop {
            let (mut stream, _) =
                self.listener.accept().await.map_err(|error| {
                    McpError::OAuth(format!("loopback listener failed: {error}"))
                })?;
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 2048];
            loop {
                let read = stream
                    .read(&mut chunk)
                    .await
                    .map_err(|error| McpError::OAuth(format!("callback read failed: {error}")))?;
                if read == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..read]);
                if buffer.windows(4).any(|window| window == b"\r\n\r\n")
                    || buffer.len() >= LOOPBACK_READ_LIMIT
                {
                    break;
                }
            }
            let request = String::from_utf8_lossy(&buffer);
            let target = request
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/");
            let (path, query) = target.split_once('?').unwrap_or((target, ""));
            if path != "/callback" {
                let _ = write_http_response(&mut stream, 404, "Not found").await;
                continue;
            }
            let params = parse_query(query);
            if let Some(error) = params.get("error") {
                let description = params
                    .get("error_description")
                    .map(String::as_str)
                    .unwrap_or("");
                let _ = write_http_response(&mut stream, 400, "Authorization failed.").await;
                return Err(McpError::OAuth(format!(
                    "authorization denied ({error}){}{}",
                    if description.is_empty() { "" } else { ": " },
                    description
                )));
            }
            if params.get("state").map(String::as_str) != Some(self.state.as_str()) {
                let _ = write_http_response(&mut stream, 400, "Invalid state.").await;
                return Err(McpError::OAuth("OAuth callback state mismatch".into()));
            }
            let Some(code) = params.get("code").filter(|code| !code.is_empty()) else {
                let _ = write_http_response(&mut stream, 400, "Missing code.").await;
                return Err(McpError::OAuth("OAuth callback missing code".into()));
            };
            let _ = write_http_response(
                &mut stream,
                200,
                "OmniCode MCP authorization complete. You can close this window.",
            )
            .await;
            return Ok(code.clone());
        }
    }

    async fn exchange_code(&self, code: &str) -> crate::Result<TokenBundle> {
        admit_url(&self.metadata.token_endpoint, self.allow_private_network)?;
        let mut form: Vec<(&str, &str)> = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &self.redirect_uri),
            ("client_id", &self.registration.client_id),
            ("code_verifier", &self.code_verifier),
        ];
        if let Some(secret) = self.registration.client_secret.as_deref() {
            form.push(("client_secret", secret));
        }
        if !self.metadata.resource.is_empty() {
            form.push(("resource", &self.metadata.resource));
        }
        let payload = post_form_json(
            &self.metadata.token_endpoint,
            self.allow_private_network,
            &form,
            "OAuth token exchange",
        )
        .await?;
        let now = now_secs();
        let token = parse_token_bundle(&payload, now, None)?;
        let canonical = canonical_server_key(&self.server_url)?;
        let entry = OAuthEntry {
            server_url: canonical,
            resource: Some(self.metadata.resource.clone()).filter(|value| !value.is_empty()),
            issuer: Some(self.metadata.issuer.clone()).filter(|value| !value.is_empty()),
            authorization_endpoint: Some(self.metadata.authorization_endpoint.clone()),
            token_endpoint: self.metadata.token_endpoint.clone(),
            registration_endpoint: self.metadata.registration_endpoint.clone(),
            revocation_endpoint: self.metadata.revocation_endpoint.clone(),
            client_id: self.registration.client_id.clone(),
            client_secret: self.registration.client_secret.clone(),
            redirect_uri: Some(self.redirect_uri.clone()),
            scope: token.scope.clone(),
            token: Some(token.clone()),
            updated_at: now,
        };
        let mut store = OAuthStore::read(&self.store_path)?;
        store.set(&self.server_url, entry)?;
        store.write(&self.store_path)?;
        Ok(token)
    }
}

async fn write_http_response(
    stream: &mut tokio::net::TcpStream,
    status: u16,
    body: &str,
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        _ => "Bad Request",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
                if let Some(byte) = hex.and_then(|text| u8::from_str_radix(text, 16).ok()) {
                    out.push(byte);
                    index += 3;
                } else {
                    out.push(bytes[index]);
                    index += 1;
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query(query: &str) -> std::collections::BTreeMap<String, String> {
    let mut params = std::collections::BTreeMap::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        params.insert(percent_decode(key), percent_decode(value));
    }
    params
}

/// Try to open an authorization URL in the system browser (`open`/`xdg-open`).
pub fn open_in_browser(url: &str) -> bool {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(target_os = "macos"))]
    let program = "xdg-open";
    std::process::Command::new(program)
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok()
}

/// Discover metadata, register a public client, bind the loopback listener
/// and prepare the authorization URL. Call [`PendingLogin::wait`] to complete.
pub async fn begin_login(server_url: &str, options: OAuthOptions) -> crate::Result<PendingLogin> {
    admit_url(server_url, options.allow_private_network)?;
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|error| McpError::OAuth(format!("failed to bind loopback listener: {error}")))?;
    let port = listener
        .local_addr()
        .map_err(|error| McpError::OAuth(format!("loopback address unavailable: {error}")))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let metadata = discover_metadata(server_url, options.allow_private_network).await?;
    let registration = register_client(
        &metadata,
        &redirect_uri,
        options.allow_private_network,
        "OmniCode MCP",
    )
    .await?;
    let pkce = generate_pkce()?;
    let state = generate_state()?;
    let authorization_url = build_authorization_url(
        &metadata,
        &registration,
        &redirect_uri,
        &state,
        &pkce.challenge,
    )?;
    Ok(PendingLogin {
        server_url: server_url.to_string(),
        authorization_url,
        redirect_uri,
        state,
        metadata,
        registration,
        code_verifier: pkce.verifier,
        listener,
        store_path: options.store_path,
        allow_private_network: options.allow_private_network,
    })
}

/// High-level interactive login: opens the browser (or prints the URL) and
/// waits for the loopback callback, saving tokens on success.
pub async fn login_oauth(server_url: &str, options: OAuthOptions) -> crate::Result<TokenBundle> {
    let timeout_ms = options.timeout_ms;
    let open_browser = options.open_browser;
    let pending = begin_login(server_url, options).await?;
    let url = pending.authorization_url().to_string();
    if !(open_browser && open_in_browser(&url)) {
        eprintln!("Open this URL to authorize the MCP server:\n{url}");
    }
    pending.wait(timeout_ms).await
}
