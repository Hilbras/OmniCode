//! Client identity headers (`x-omnicode-client-*`) and surface type.

use axum::http::HeaderMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiErrorCode};

const MAX_CLIENT_FIELD_CHARS: usize = 128;

pub const HEADER_CLIENT_ID: &str = "x-omnicode-client-id";
pub const HEADER_CLIENT_NAME: &str = "x-omnicode-client-name";
pub const HEADER_CLIENT_VERSION: &str = "x-omnicode-client-version";
pub const HEADER_CLIENT_UI_MODE: &str = "x-omnicode-client-ui-mode";

/// Surface type reported by a client.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ClientUiMode {
    #[default]
    Cli,
    Web,
    Desktop,
    Mobile,
}

impl ClientUiMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cli" => Some(ClientUiMode::Cli),
            "web" => Some(ClientUiMode::Web),
            "desktop" => Some(ClientUiMode::Desktop),
            "mobile" => Some(ClientUiMode::Mobile),
            _ => None,
        }
    }
}

/// Calling client identity (from `x-omnicode-client-*` headers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ClientIdentity {
    pub client_id: String,
    pub client_name: String,
    pub client_version: String,
    pub client_ui_mode: ClientUiMode,
}

impl Default for ClientIdentity {
    fn default() -> Self {
        Self {
            client_id: "local".to_string(),
            client_name: "local".to_string(),
            client_version: String::new(),
            client_ui_mode: ClientUiMode::Cli,
        }
    }
}

fn header_text(headers: &HeaderMap, name: &str) -> Result<Option<String>, ApiError> {
    let Some(raw) = headers.get(name) else {
        return Ok(None);
    };
    let text = raw.to_str().map_err(|_| {
        ApiError::new(
            ApiErrorCode::InvalidRequest,
            format!("header {name} is not valid ASCII"),
        )
    })?;
    let trimmed = text.trim();
    if trimmed.len() > MAX_CLIENT_FIELD_CHARS || trimmed.chars().any(char::is_control) {
        return Err(ApiError::new(
            ApiErrorCode::InvalidRequest,
            format!("header {name} is too long or contains control characters"),
        ));
    }
    Ok(Some(trimmed.to_string()))
}

impl ClientIdentity {
    /// Parse `x-omnicode-client-*` headers; `None` when none are present.
    pub fn from_headers(headers: &HeaderMap) -> Result<Option<Self>, ApiError> {
        let id = header_text(headers, HEADER_CLIENT_ID)?;
        let name = header_text(headers, HEADER_CLIENT_NAME)?;
        let version = header_text(headers, HEADER_CLIENT_VERSION)?;
        let mode = header_text(headers, HEADER_CLIENT_UI_MODE)?;
        if id.is_none() && name.is_none() && version.is_none() && mode.is_none() {
            return Ok(None);
        }
        let client_ui_mode = match mode.as_deref() {
            None => ClientUiMode::Cli,
            Some(raw) => ClientUiMode::parse(raw).ok_or_else(|| {
                ApiError::new(
                    ApiErrorCode::InvalidRequest,
                    format!("invalid client ui mode '{raw}'"),
                )
                .with_details(serde_json::json!({
                    "field": "clientUiMode",
                    "allowed": ["cli", "web", "desktop", "mobile"]
                }))
            })?,
        };
        Ok(Some(Self {
            client_id: id.unwrap_or_else(|| "local".to_string()),
            client_name: name.unwrap_or_else(|| "local".to_string()),
            client_version: version.unwrap_or_default(),
            client_ui_mode,
        }))
    }
}
