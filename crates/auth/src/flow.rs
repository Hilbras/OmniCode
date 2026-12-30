//! Device login driver, cancellation and interval rules (spec 0029).

use std::sync::Arc;
use std::time::Duration;

use omnicode_egress::EgressClient;
use tokio::sync::watch;

use crate::device::{
    DeviceAuthorization, DevicePollResult, OAuthFlowConfig, now_secs, poll_device_token_at,
    request_device_authorization,
};
use crate::error::AuthError;
use crate::storage::{TokenInfo, TokenStorage};

pub const DEFAULT_DEVICE_TIMEOUT_SECS: u64 = 15 * 60;
pub const SLOW_DOWN_INCREMENT_SECS: u64 = 5;

/// Cancellation handle (watch-backed so a pending poll/sleep wakes promptly).
#[derive(Debug, Clone, Default)]
pub struct AuthCancel {
    tx: watch::Sender<bool>,
}

impl AuthCancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        let _ = self.tx.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.tx.borrow()
    }

    pub async fn cancelled(&self) {
        if *self.tx.borrow() {
            return;
        }
        let mut rx = self.tx.subscribe();
        let _ = rx.wait_for(|value| *value).await;
    }
}

/// Callback invoked once the verification URL and user code are available.
pub type DeviceCodeCallback = Arc<dyn Fn(&DeviceAuthorization) + Send + Sync>;

/// Device-login driver options.
#[derive(Clone)]
pub struct LoginOptions {
    pub cancel: AuthCancel,
    pub timeout_secs: u64,
    /// Called once the verification URL + user code are available.
    pub on_device_code: Option<DeviceCodeCallback>,
}

impl Default for LoginOptions {
    fn default() -> Self {
        Self {
            cancel: AuthCancel::new(),
            timeout_secs: DEFAULT_DEVICE_TIMEOUT_SECS,
            on_device_code: None,
        }
    }
}

/// RFC 8628 §3.5 interval adjustment (permanent +5s on `slow_down`).
pub fn next_interval(current: u64, error_code: &str) -> u64 {
    if error_code == "slow_down" {
        current.saturating_add(SLOW_DOWN_INCREMENT_SECS)
    } else {
        current
    }
}

/// Drive the full device login flow: request a code, poll until approved
/// (honoring `slow_down`, pending, expiry, denial and cancellation) and store
/// the token. A local wall-clock timeout guards against endless pending.
pub async fn login_with_device(
    client: &EgressClient,
    config: &OAuthFlowConfig,
    storage: &TokenStorage,
    options: LoginOptions,
) -> Result<TokenInfo, AuthError> {
    let deadline = now_secs().saturating_add(options.timeout_secs as i64);
    if options.cancel.is_cancelled() {
        return Err(AuthError::Cancelled);
    }
    if now_secs() >= deadline {
        return Err(AuthError::DeviceCodeTimeout);
    }
    let auth = request_device_authorization(client, config).await?;
    if let Some(callback) = &options.on_device_code {
        callback(&auth);
    }
    let mut interval = auth.interval.max(1);
    loop {
        if options.cancel.is_cancelled() {
            return Err(AuthError::Cancelled);
        }
        if now_secs() >= deadline {
            return Err(AuthError::DeviceCodeTimeout);
        }
        match poll_device_token_at(client, config, &auth.device_code, now_secs()).await? {
            DevicePollResult::Success(token) => {
                storage.save(&config.name, &token)?;
                return Ok(token);
            }
            DevicePollResult::Denied { description } => {
                return Err(AuthError::AccessDenied(if description.is_empty() {
                    "Authorization denied.".to_string()
                } else {
                    description
                }));
            }
            DevicePollResult::Expired => return Err(AuthError::DeviceCodeExpired),
            DevicePollResult::Pending { error_code, .. } => {
                interval = next_interval(interval, &error_code);
            }
        }
        tokio::select! {
            biased;
            _ = options.cancel.cancelled() => return Err(AuthError::Cancelled),
            _ = tokio::time::sleep(Duration::from_secs(interval)) => {}
        }
    }
}
