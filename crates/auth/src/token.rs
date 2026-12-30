//! OAuth token refresh/revocation and freshness helpers (spec 0029).

use std::time::Duration;

use omnicode_egress::EgressClient;
use serde_json::Value;

use crate::device::{
    OAuthFlowConfig, host, map_transport, now_secs, parse_json, pick_error_detail, request_headers,
    token_from_payload,
};
use crate::error::AuthError;
use crate::storage::{TokenInfo, TokenStorage};

const MIN_REFRESH_THRESHOLD_SECS: i64 = 300;
const REFRESH_THRESHOLD_RATIO: f64 = 0.5;

/// Refresh retry/backoff knobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefreshOptions {
    pub max_attempts: u32,
    pub base_delay_ms: u64,
}

impl Default for RefreshOptions {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            base_delay_ms: 1_000,
        }
    }
}

/// Refresh threshold: max(300s, 50% of `expires_in`).
pub fn refresh_threshold_secs(expires_in: u64) -> i64 {
    if expires_in == 0 {
        MIN_REFRESH_THRESHOLD_SECS
    } else {
        let ratio = (expires_in as f64 * REFRESH_THRESHOLD_RATIO) as i64;
        MIN_REFRESH_THRESHOLD_SECS.max(ratio)
    }
}

/// Whether a stored token is within its refresh window.
pub fn needs_refresh(token: &TokenInfo, now_secs: i64) -> bool {
    if token.expires_at == 0 {
        return false;
    }
    let remaining = token.expires_at.saturating_sub(now_secs);
    remaining < refresh_threshold_secs(token.expires_in)
}

/// Load a stored token, refreshing and re-saving it when expired/within the
/// refresh threshold (or when `force` is set).
pub async fn ensure_fresh_token(
    client: &EgressClient,
    config: &OAuthFlowConfig,
    storage: &TokenStorage,
    force: bool,
    options: RefreshOptions,
) -> Result<TokenInfo, AuthError> {
    let Some(token) = storage.load(&config.name)? else {
        return Err(AuthError::MissingToken(config.name.clone()));
    };
    let now = now_secs();
    if force || needs_refresh(&token, now) {
        let refreshed =
            refresh_access_token(client, config, &token.refresh_token, options, now).await?;
        storage.save(&config.name, &refreshed)?;
        return Ok(refreshed);
    }
    Ok(token)
}

/// Exchange a refresh token for a fresh token bundle; retries 429/5xx and
/// transport failures with exponential backoff, maps 401/403/`invalid_grant`
/// to `Unauthorized`.
pub async fn refresh_access_token(
    client: &EgressClient,
    config: &OAuthFlowConfig,
    refresh_token: &str,
    options: RefreshOptions,
    now: i64,
) -> Result<TokenInfo, AuthError> {
    let url = format!("{}/api/oauth/token", host(config));
    let attempts = options.max_attempts.max(1);
    let mut last_error: Option<AuthError> = None;
    for attempt in 0..attempts {
        let result = client
            .post_form(
                &url,
                &request_headers()?,
                &[
                    ("client_id", config.client_id.as_str()),
                    ("grant_type", "refresh_token"),
                    ("refresh_token", refresh_token),
                ],
            )
            .await;
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                last_error = Some(map_transport(error));
                if attempt + 1 < attempts {
                    sleep_backoff(options.base_delay_ms, attempt).await;
                    continue;
                }
                break;
            }
        };
        let data = parse_json(&response.body);
        if response.status == 200 && data.get("access_token").is_some() {
            return token_from_payload(&data, now);
        }
        let detail = pick_error_detail(&data);
        let error_code = data.get("error").and_then(Value::as_str).unwrap_or("");
        if response.status == 401 || response.status == 403 || error_code == "invalid_grant" {
            return Err(AuthError::Unauthorized(if detail.is_empty() {
                "Token refresh unauthorized.".to_string()
            } else {
                detail
            }));
        }
        let message = if detail.is_empty() {
            format!("Token refresh failed (HTTP {}).", response.status)
        } else {
            detail
        };
        if matches!(response.status, 429 | 500 | 502 | 503 | 504) {
            last_error = Some(AuthError::OAuth(message));
            if attempt + 1 < attempts {
                sleep_backoff(options.base_delay_ms, attempt).await;
                continue;
            }
            break;
        }
        return Err(AuthError::OAuth(message));
    }
    Err(last_error
        .unwrap_or_else(|| AuthError::OAuth("Token refresh failed after retries.".into())))
}

pub(crate) async fn sleep_backoff(base_delay_ms: u64, attempt: u32) {
    if base_delay_ms == 0 {
        return;
    }
    let delay = base_delay_ms.saturating_mul(1u64 << attempt.min(10));
    tokio::time::sleep(Duration::from_millis(delay)).await;
}

/// POST `/api/oauth/revoke` for an access or refresh token.
pub async fn revoke_token(
    client: &EgressClient,
    config: &OAuthFlowConfig,
    token: &str,
    token_type_hint: Option<&str>,
) -> Result<(), AuthError> {
    let url = format!("{}/api/oauth/revoke", host(config));
    let mut form: Vec<(&str, &str)> =
        vec![("client_id", config.client_id.as_str()), ("token", token)];
    if let Some(hint) = token_type_hint {
        form.push(("token_type_hint", hint));
    }
    let response = client
        .post_form(&url, &request_headers()?, &form)
        .await
        .map_err(map_transport)?;
    if (200..300).contains(&response.status) {
        return Ok(());
    }
    let data = parse_json(&response.body);
    Err(AuthError::OAuth(format!(
        "Token revocation failed (HTTP {}): {}",
        response.status,
        pick_error_detail(&data)
    )))
}
