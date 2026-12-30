//! Provider errors + retry classification.

use crate::types::{StreamEvent, Usage};
use omnicode_egress::policy::EgressError;
use omnicode_egress::redact_keys;

/// Retry taxonomy shared between provider adapters, the agent loop and the SDK.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryClass {
    RateLimit,
    ProviderInternal,
    TransportUnsent,
    TransportUnknownDelivery,
    IncompleteStream,
    Auth,
    InvalidRequest,
    Schema,
    ContentFilter,
    Unknown,
}

impl RetryClass {
    pub const ALL: [RetryClass; 10] = [
        RetryClass::RateLimit,
        RetryClass::ProviderInternal,
        RetryClass::TransportUnsent,
        RetryClass::TransportUnknownDelivery,
        RetryClass::IncompleteStream,
        RetryClass::Auth,
        RetryClass::InvalidRequest,
        RetryClass::Schema,
        RetryClass::ContentFilter,
        RetryClass::Unknown,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            RetryClass::RateLimit => "rate_limit",
            RetryClass::ProviderInternal => "provider_internal",
            RetryClass::TransportUnsent => "transport_unsent",
            RetryClass::TransportUnknownDelivery => "transport_unknown_delivery",
            RetryClass::IncompleteStream => "incomplete_stream",
            RetryClass::Auth => "auth",
            RetryClass::InvalidRequest => "invalid_request",
            RetryClass::Schema => "schema",
            RetryClass::ContentFilter => "content_filter",
            RetryClass::Unknown => "unknown",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|class| class.as_str() == raw.trim())
    }

    /// Whether an error of this class is transient and may be retried.
    pub fn retryable(self) -> bool {
        matches!(
            self,
            RetryClass::RateLimit
                | RetryClass::ProviderInternal
                | RetryClass::TransportUnsent
                | RetryClass::TransportUnknownDelivery
                | RetryClass::IncompleteStream
        )
    }
}

/// One model-call failure with retry metadata; optionally carries partial
/// streamed events from an incomplete stream.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelCallFailure {
    pub class: RetryClass,
    pub message: String,
    pub retry_after_ms: Option<u64>,
    pub partial: Vec<StreamEvent>,
}

const MODEL_ERROR_PREFIX: &str = "omnicode-model-error:v1:";

impl ModelCallFailure {
    pub fn new(class: RetryClass, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
            retry_after_ms: None,
            partial: Vec::new(),
        }
    }

    pub fn with_retry_after_ms(mut self, retry_after_ms: Option<u64>) -> Self {
        self.retry_after_ms = retry_after_ms;
        self
    }

    pub fn with_partial(mut self, partial: Vec<StreamEvent>) -> Self {
        self.partial = partial;
        self
    }

    /// Encode into the string error channel used by `TurnHooks::model_call`.
    pub fn encode(&self) -> String {
        let value = serde_json::json!({
            "class": self.class.as_str(),
            "message": self.message,
            "retry_after_ms": self.retry_after_ms,
            "partial": self.partial,
        });
        format!("{MODEL_ERROR_PREFIX}{value}")
    }

    /// Decode an encoded failure, or classify a plain message best-effort.
    pub fn decode(raw: &str) -> Self {
        if let Some(json) = raw.strip_prefix(MODEL_ERROR_PREFIX)
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(json)
        {
            let class = value
                .get("class")
                .and_then(|v| v.as_str())
                .and_then(RetryClass::parse)
                .unwrap_or(RetryClass::Unknown);
            let message = value
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or(raw)
                .to_string();
            let retry_after_ms = value.get("retry_after_ms").and_then(|v| v.as_u64());
            let partial = value
                .get("partial")
                .cloned()
                .and_then(|p| serde_json::from_value::<Vec<StreamEvent>>(p).ok())
                .unwrap_or_default();
            return Self {
                class,
                message,
                retry_after_ms,
                partial,
            };
        }
        Self::new(classify_text(raw), raw)
    }
}

/// Provider error.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ProviderError {
    #[error("egress: {0}")]
    Egress(#[from] EgressError),
    #[error("provider returned HTTP {status}: {body}")]
    Http { status: u16, body: String },
    #[error("missing API key for provider '{0}'")]
    MissingApiKey(String),
    #[error("invalid provider configuration: {0}")]
    Config(String),
    #[error("failed to decode provider response: {0}")]
    Decode(String),
    #[error("provider stream ended without a stop reason")]
    IncompleteStream,
    #[error("provider stream stalled: no data for {timeout_ms} ms")]
    StreamStalled { timeout_ms: u64 },
    #[error(
        "credential pool exhausted for provider '{provider}' after {attempts} attempt(s): {last_error}"
    )]
    CredentialPoolExhausted {
        provider: String,
        attempts: usize,
        retry_after_ms: Option<u64>,
        last_error: String,
    },
}

impl ProviderError {
    /// Retry taxonomy class for this error.
    pub fn retry_class(&self) -> RetryClass {
        match self {
            ProviderError::IncompleteStream | ProviderError::StreamStalled { .. } => {
                RetryClass::IncompleteStream
            }
            ProviderError::CredentialPoolExhausted { .. } => RetryClass::RateLimit,
            ProviderError::MissingApiKey(_) => RetryClass::Auth,
            ProviderError::Config(_) => RetryClass::InvalidRequest,
            ProviderError::Decode(_) => RetryClass::Schema,
            ProviderError::Http { status, body } => classify_http(*status, body),
            ProviderError::Egress(err) => classify_egress(err),
        }
    }

    /// Provider-requested retry delay in milliseconds, when present.
    pub fn retry_after_ms(&self) -> Option<u64> {
        match self {
            ProviderError::Http { body, .. } => parse_retry_after(body),
            ProviderError::Egress(EgressError::Http(text)) => parse_retry_after(text),
            ProviderError::CredentialPoolExhausted { retry_after_ms, .. } => *retry_after_ms,
            _ => None,
        }
    }

    /// Return a copy with every known key value scrubbed from text fields.
    pub fn redact(&self, keys: &[String]) -> Self {
        match self {
            ProviderError::Http { status, body } => Self::Http {
                status: *status,
                body: redact_keys(body, keys),
            },
            ProviderError::MissingApiKey(id) => Self::MissingApiKey(id.clone()),
            ProviderError::Config(message) => Self::Config(redact_keys(message, keys)),
            ProviderError::Decode(message) => Self::Decode(redact_keys(message, keys)),
            ProviderError::IncompleteStream => Self::IncompleteStream,
            ProviderError::StreamStalled { timeout_ms } => Self::StreamStalled {
                timeout_ms: *timeout_ms,
            },
            ProviderError::CredentialPoolExhausted {
                provider,
                attempts,
                retry_after_ms,
                last_error,
            } => Self::CredentialPoolExhausted {
                provider: provider.clone(),
                attempts: *attempts,
                retry_after_ms: *retry_after_ms,
                last_error: redact_keys(last_error, keys),
            },
            ProviderError::Egress(err) => Self::Egress(redact_egress(err, keys)),
        }
    }

    /// Convert into the structured failure passed through `model_call`.
    pub fn into_model_call_failure(self, partial: Vec<StreamEvent>) -> ModelCallFailure {
        let class = self.retry_class();
        let retry_after_ms = self.retry_after_ms();
        let message = self.to_string();
        ModelCallFailure {
            class,
            message,
            retry_after_ms,
            partial,
        }
    }
}

fn classify_http(status: u16, body: &str) -> RetryClass {
    let lower = body.to_ascii_lowercase();
    if status == 200 {
        // SSE error payloads arrive with HTTP 200.
        return classify_text(&lower);
    }
    match status {
        429 => RetryClass::RateLimit,
        401 | 403 => RetryClass::Auth,
        408 | 425 => RetryClass::ProviderInternal,
        400 | 404 | 405 | 409 | 413 | 422 => RetryClass::InvalidRequest,
        500..=599 => RetryClass::ProviderInternal,
        _ if lower.contains("rate limit") || lower.contains("rate_limit") => RetryClass::RateLimit,
        _ if lower.contains("authentication") || lower.contains("invalid api key") => {
            RetryClass::Auth
        }
        _ if lower.contains("invalid request") || lower.contains("bad request") => {
            RetryClass::InvalidRequest
        }
        _ if lower.contains("content_filter") || lower.contains("content filter") => {
            RetryClass::ContentFilter
        }
        _ => RetryClass::Unknown,
    }
}

fn classify_egress(err: &EgressError) -> RetryClass {
    match err {
        EgressError::StreamStalled { .. } => RetryClass::IncompleteStream,
        EgressError::Http(text) => {
            if let Some(status) = parse_http_status(text) {
                classify_http(status, text)
            } else {
                classify_text(text)
            }
        }
        EgressError::Request(text) => {
            let lower = text.to_ascii_lowercase();
            if lower.contains("timed out")
                || lower.contains("timeout")
                || lower.contains("reset")
                || lower.contains("closed")
                || lower.contains("broken pipe")
                || lower.contains("stream")
            {
                RetryClass::TransportUnknownDelivery
            } else {
                RetryClass::TransportUnsent
            }
        }
        EgressError::Unresolved(_) => RetryClass::TransportUnsent,
        EgressError::InvalidUrl(_)
        | EgressError::BadScheme(_)
        | EgressError::CredentialsInUrl(_)
        | EgressError::NoHost(_)
        | EgressError::PrivateNetwork(_)
        | EgressError::TooManyRedirects(_)
        | EgressError::BodyTooLarge { .. }
        | EgressError::HostNotAllowed(_)
        | EgressError::Broker(_) => RetryClass::InvalidRequest,
    }
}

fn redact_egress(err: &EgressError, keys: &[String]) -> EgressError {
    match err {
        EgressError::InvalidUrl(text) => EgressError::InvalidUrl(redact_keys(text, keys)),
        EgressError::BadScheme(text) => EgressError::BadScheme(redact_keys(text, keys)),
        EgressError::CredentialsInUrl(text) => {
            EgressError::CredentialsInUrl(redact_keys(text, keys))
        }
        EgressError::NoHost(text) => EgressError::NoHost(redact_keys(text, keys)),
        EgressError::PrivateNetwork(text) => EgressError::PrivateNetwork(redact_keys(text, keys)),
        EgressError::Unresolved(text) => EgressError::Unresolved(redact_keys(text, keys)),
        EgressError::TooManyRedirects(hops) => EgressError::TooManyRedirects(*hops),
        EgressError::BodyTooLarge { limit } => EgressError::BodyTooLarge { limit: *limit },
        EgressError::StreamStalled { timeout_ms } => EgressError::StreamStalled {
            timeout_ms: *timeout_ms,
        },
        EgressError::Http(text) => EgressError::Http(redact_keys(text, keys)),
        EgressError::Request(text) => EgressError::Request(redact_keys(text, keys)),
        EgressError::HostNotAllowed(text) => EgressError::HostNotAllowed(redact_keys(text, keys)),
        EgressError::Broker(text) => EgressError::Broker(redact_keys(text, keys)),
    }
}

fn classify_text(text: &str) -> RetryClass {
    let lower = text.to_ascii_lowercase();
    if lower.contains("content_filter")
        || lower.contains("content filter")
        || lower.contains("content-filter")
        || lower.contains("prohibited_content")
    {
        RetryClass::ContentFilter
    } else if lower.contains("rate_limit")
        || lower.contains("rate limit")
        || lower.contains("too many requests")
        || lower.contains("overloaded")
    {
        RetryClass::RateLimit
    } else if lower.contains("authentication")
        || lower.contains("unauthorized")
        || lower.contains("invalid_api_key")
        || lower.contains("invalid api key")
        || lower.contains("permission")
    {
        RetryClass::Auth
    } else if lower.contains("schema") || lower.contains("decode") {
        RetryClass::Schema
    } else if lower.contains("invalid_request")
        || lower.contains("invalid request")
        || lower.contains("bad request")
    {
        RetryClass::InvalidRequest
    } else if lower.contains("internal") || lower.contains("server_error") {
        RetryClass::ProviderInternal
    } else {
        RetryClass::Unknown
    }
}

fn parse_http_status(text: &str) -> Option<u16> {
    let index = text.find("HTTP ")?;
    let rest = &text[index + 5..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn parse_retry_after(text: &str) -> Option<u64> {
    let lower = text.to_ascii_lowercase();
    for marker in [
        "retry-after-seconds:",
        "\"retry_after_ms\":",
        "\"retry_after\":",
        "\"retry-after\":",
        "retry_after_ms=",
    ] {
        if let Some(index) = lower.find(marker) {
            let rest = lower[index + marker.len()..].trim_start();
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(value) = digits.parse::<u64>() {
                return Some(if marker == "retry-after-seconds:" {
                    value.saturating_mul(1000)
                } else {
                    value
                });
            }
        }
    }
    None
}

/// A stream event plus the running usage snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderChunk {
    pub event: crate::types::StreamEvent,
    pub usage: Usage,
}
