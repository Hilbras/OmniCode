//! OAuth token parsing, refresh, validity and revocation (spec 0030b).

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use omnicode_egress::headers;
use serde_json::Value;

use crate::oauth::{OAuthEntry, OAuthStore, TokenBundle, TokenStore};
use crate::oauth_metadata::{admit_url, oauth_client, post_form_json};
use crate::protocol::McpError;
use crate::transport_http::map_egress;

const REVOKE_TIMEOUT_MS: u64 = 30_000;

/// Current unix seconds.
pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}

fn unsigned(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(number) => number
            .as_u64()
            .or_else(|| number.as_f64().filter(|v| *v > 0.0).map(|v| v as u64)),
        Value::String(text) => text.trim().parse::<u64>().ok().filter(|v| *v > 0),
        _ => None,
    }
}

/// Parse an OAuth token response (`access_token`, optional refresh/expiry).
pub fn parse_token_bundle(
    payload: &Value,
    now_unix: i64,
    previous_refresh: Option<&str>,
) -> crate::Result<TokenBundle> {
    let access_token = nonempty(
        payload
            .get("access_token")
            .and_then(Value::as_str)
            .or_else(|| payload.get("access_token").and_then(Value::as_str)),
    )
    .ok_or_else(|| McpError::OAuth("token response missing access_token".into()))?
    .to_string();
    let refresh_token = nonempty(payload.get("refresh_token").and_then(Value::as_str))
        .map(str::to_string)
        .or_else(|| nonempty(previous_refresh).map(str::to_string));
    let expires_at = unsigned(payload.get("expires_in"))
        .map(|seconds| now_unix.saturating_add(seconds.min(i64::MAX as u64) as i64));
    let scope = nonempty(payload.get("scope").and_then(Value::as_str)).map(str::to_string);
    let token_type = nonempty(payload.get("token_type").and_then(Value::as_str))
        .map(str::to_string)
        .or_else(|| Some("Bearer".to_string()));
    Ok(TokenBundle {
        access_token,
        refresh_token,
        expires_at,
        scope,
        token_type,
    })
}

/// Refresh the stored access token for `server_url` using its refresh token.
/// The refreshed bundle is saved back to the 0600 store.
pub async fn refresh_oauth_token(
    server_url: &str,
    store_path: &Path,
    allow_private_network: bool,
    now_unix: i64,
) -> crate::Result<TokenBundle> {
    let mut store = OAuthStore::read(store_path)?;
    let mut entry: OAuthEntry = store
        .get(server_url)
        .cloned()
        .ok_or_else(|| McpError::OAuth(format!("no OAuth registration stored for {server_url}")))?;
    let token = entry
        .token
        .as_ref()
        .ok_or_else(|| McpError::OAuth(format!("no OAuth token stored for {server_url}")))?;
    let refresh_token = nonempty(token.refresh_token.as_deref())
        .ok_or_else(|| {
            McpError::OAuth(format!(
                "OAuth token for {server_url} has no refresh_token; re-run MCP OAuth login"
            ))
        })?
        .to_string();
    if entry.token_endpoint.trim().is_empty() {
        return Err(McpError::OAuth(
            "stored OAuth entry has no token_endpoint".into(),
        ));
    }
    if entry.client_id.trim().is_empty() {
        return Err(McpError::OAuth(
            "stored OAuth entry has no client_id".into(),
        ));
    }
    let mut form: Vec<(&str, &str)> = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", &refresh_token),
        ("client_id", &entry.client_id),
    ];
    if let Some(secret) = nonempty(entry.client_secret.as_deref()) {
        form.push(("client_secret", secret));
    }
    if let Some(resource) = nonempty(entry.resource.as_deref()) {
        form.push(("resource", resource));
    }
    let payload = post_form_json(
        &entry.token_endpoint,
        allow_private_network,
        &form,
        "OAuth token refresh",
    )
    .await?;
    let mut refreshed = parse_token_bundle(&payload, now_unix, Some(&refresh_token))?;
    if refreshed.scope.is_none() {
        refreshed.scope = token.scope.clone();
    }
    if entry.scope.is_none() {
        entry.scope = refreshed.scope.clone();
    }
    entry.token = Some(refreshed.clone());
    entry.updated_at = now_unix;
    store.set(server_url, entry)?;
    store.write(store_path)?;
    Ok(refreshed)
}

/// Return a usable access token for `server_url`, refreshing an expired token
/// exactly once when a refresh token is stored.
pub async fn ensure_valid_token(
    server_url: &str,
    store_path: &Path,
    allow_private_network: bool,
    now_unix: i64,
) -> crate::Result<String> {
    let store = OAuthStore::read(store_path)?;
    let entry = store.get(server_url).ok_or_else(|| {
        McpError::OAuth(format!(
            "no OAuth token stored for {server_url}; run MCP OAuth login"
        ))
    })?;
    let token = entry.token.as_ref().ok_or_else(|| {
        McpError::OAuth(format!(
            "no OAuth token stored for {server_url}; run MCP OAuth login"
        ))
    })?;
    if !token.access_token.trim().is_empty() && !TokenStore::is_expired(token, now_unix) {
        return Ok(token.access_token.clone());
    }
    if nonempty(token.refresh_token.as_deref()).is_some() {
        let refreshed =
            refresh_oauth_token(server_url, store_path, allow_private_network, now_unix).await?;
        return Ok(refreshed.access_token);
    }
    Err(McpError::OAuth(format!(
        "OAuth token for {server_url} is expired and has no refresh_token; re-run MCP OAuth login"
    )))
}

/// Best-effort remote revocation plus local entry removal.
pub async fn revoke_oauth_token(
    server_url: &str,
    store_path: &Path,
    allow_private_network: bool,
) -> crate::Result<()> {
    let mut store = OAuthStore::read(store_path)?;
    let Some(entry) = store.get(server_url).cloned() else {
        return Ok(());
    };
    store.remove(server_url)?;
    store.write(store_path)?;
    let Some(endpoint) = nonempty(entry.revocation_endpoint.as_deref()) else {
        return Ok(());
    };
    let Some(token) = entry.token.as_ref() else {
        return Ok(());
    };
    let revoke = if let Some(refresh) = nonempty(token.refresh_token.as_deref()) {
        (refresh, "refresh_token")
    } else if nonempty(Some(token.access_token.as_str())).is_some() {
        (token.access_token.as_str(), "access_token")
    } else {
        return Ok(());
    };
    admit_url(endpoint, allow_private_network)?;
    let client = oauth_client(allow_private_network)?;
    let headers = headers(&[("accept", "application/json")]).map_err(map_egress)?;
    let mut form: Vec<(&str, &str)> = vec![("token", revoke.0), ("token_type_hint", revoke.1)];
    if !entry.client_id.trim().is_empty() {
        form.push(("client_id", entry.client_id.as_str()));
    }
    let response = tokio::time::timeout(
        Duration::from_millis(REVOKE_TIMEOUT_MS),
        client.post_form(endpoint, &headers, &form),
    )
    .await
    .map_err(|_| McpError::Timeout(REVOKE_TIMEOUT_MS))?
    .map_err(map_egress)?;
    if !(200..300).contains(&response.status) {
        let detail: String = response.body.chars().take(300).collect();
        return Err(McpError::OAuth(format!(
            "token revocation failed (HTTP {}): {detail}",
            response.status
        )));
    }
    Ok(())
}
