//! OAuth 2.0 Device Authorization Grant (RFC 8628) against the OmniCode OAuth
//! host: device authorization, polling (pending / slow_down / expired /
//! denied), token refresh with retry, revocation and the login driver.

use std::time::{SystemTime, UNIX_EPOCH};

use omnicode_egress::{EgressClient, EgressError, headers};
use serde_json::Value;

use crate::error::AuthError;
use crate::storage::TokenInfo;

/// Client id registered with the OmniCode OAuth host (shared across regions).
pub const DEFAULT_CLIENT_ID: &str = "17e5f671-d194-4dfb-9706-5516cb48c098";
/// OAuth flow endpoint + client configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthFlowConfig {
    /// Logical provider name for storage (e.g. `omnicode`).
    pub name: String,
    /// OAuth host base URL, no trailing slash.
    pub oauth_host: String,
    pub client_id: String,
}

impl OAuthFlowConfig {
    pub fn omnicode(oauth_host: impl Into<String>) -> Self {
        Self {
            name: "omnicode".to_string(),
            oauth_host: oauth_host.into().trim_end_matches('/').to_string(),
            client_id: DEFAULT_CLIENT_ID.to_string(),
        }
    }
}

/// RFC 8628 §3.2 device authorization response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceAuthorization {
    pub user_code: String,
    pub device_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub expires_in: Option<u64>,
    pub interval: u64,
}

/// One device-token polling response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DevicePollResult {
    Success(TokenInfo),
    Pending {
        error_code: String,
        description: String,
    },
    Expired,
    Denied {
        description: String,
    },
}

/// Current unix time in seconds.
pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

pub(crate) fn host(config: &OAuthFlowConfig) -> &str {
    config.oauth_host.trim_end_matches('/')
}

pub(crate) fn request_headers() -> Result<omnicode_egress::HeaderMap, AuthError> {
    headers(&[("accept", "application/json")])
        .map_err(|error| AuthError::Connection(error.to_string()))
}

pub(crate) fn map_transport(error: EgressError) -> AuthError {
    AuthError::Connection(error.to_string())
}

pub(crate) fn parse_json(body: &str) -> Value {
    serde_json::from_str::<Value>(body).unwrap_or(Value::Null)
}

pub(crate) fn pick_error_detail(data: &Value) -> String {
    for key in ["error_description", "message", "detail", "error"] {
        if let Some(text) = data.get(key).and_then(Value::as_str) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    String::new()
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

pub(crate) fn token_from_payload(payload: &Value, now_secs: i64) -> Result<TokenInfo, AuthError> {
    let access_token = payload
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AuthError::InvalidResponse("OAuth response missing access_token".into()))?
        .to_string();
    let refresh_token = payload
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AuthError::InvalidResponse("OAuth response missing refresh_token".into()))?
        .to_string();
    let expires_in = unsigned(payload.get("expires_in"))
        .ok_or_else(|| AuthError::InvalidResponse("OAuth response missing expires_in".into()))?;
    Ok(TokenInfo {
        access_token,
        refresh_token,
        expires_at: now_secs.saturating_add(expires_in as i64),
        scope: payload
            .get("scope")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        token_type: payload
            .get("token_type")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or("Bearer")
            .to_string(),
        expires_in,
    })
}

/// POST `/api/oauth/device_authorization` and parse the device code bundle.
pub async fn request_device_authorization(
    client: &EgressClient,
    config: &OAuthFlowConfig,
) -> Result<DeviceAuthorization, AuthError> {
    let url = format!("{}/api/oauth/device_authorization", host(config));
    let response = client
        .post_form(
            &url,
            &request_headers()?,
            &[("client_id", config.client_id.as_str())],
        )
        .await
        .map_err(map_transport)?;
    let data = parse_json(&response.body);
    if response.status != 200 {
        return Err(AuthError::OAuth(format!(
            "Device authorization failed (HTTP {}): {}",
            response.status,
            pick_error_detail(&data)
        )));
    }
    let required = |key: &str| -> Result<String, AuthError> {
        data.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .ok_or_else(|| {
                AuthError::InvalidResponse(format!("Device authorization response missing {key}"))
            })
    };
    Ok(DeviceAuthorization {
        user_code: required("user_code")?,
        device_code: required("device_code")?,
        verification_uri: data
            .get("verification_uri")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        verification_uri_complete: required("verification_uri_complete")?,
        expires_in: unsigned(data.get("expires_in")),
        interval: unsigned(data.get("interval")).unwrap_or(5).max(1),
    })
}

pub(crate) async fn poll_device_token_at(
    client: &EgressClient,
    config: &OAuthFlowConfig,
    device_code: &str,
    now: i64,
) -> Result<DevicePollResult, AuthError> {
    let url = format!("{}/api/oauth/token", host(config));
    let response = client
        .post_form(
            &url,
            &request_headers()?,
            &[
                ("client_id", config.client_id.as_str()),
                ("device_code", device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
        )
        .await
        .map_err(map_transport)?;
    let data = parse_json(&response.body);
    if response.status == 200 && data.get("access_token").is_some() {
        return Ok(DevicePollResult::Success(token_from_payload(&data, now)?));
    }
    if response.status >= 500 {
        return Err(AuthError::OAuth(format!(
            "Device token polling server error (HTTP {}): {}",
            response.status,
            pick_error_detail(&data)
        )));
    }
    let error_code = data
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("unknown_error")
        .to_string();
    let detail = data
        .get("error_description")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| pick_error_detail(&data));
    match error_code.as_str() {
        "authorization_pending" | "slow_down" => Ok(DevicePollResult::Pending {
            error_code,
            description: detail,
        }),
        "expired_token" => Ok(DevicePollResult::Expired),
        "access_denied" => Ok(DevicePollResult::Denied {
            description: detail,
        }),
        _ => Err(AuthError::OAuth(format!(
            "Device token polling failed (HTTP {}): {}",
            response.status,
            if detail.is_empty() {
                error_code
            } else {
                detail
            }
        ))),
    }
}

/// POST `/api/oauth/token` with the device-code grant.
pub async fn poll_device_token(
    client: &EgressClient,
    config: &OAuthFlowConfig,
    device_code: &str,
) -> Result<DevicePollResult, AuthError> {
    poll_device_token_at(client, config, device_code, now_secs()).await
}
