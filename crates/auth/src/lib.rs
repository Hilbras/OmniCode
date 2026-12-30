//! OmniCode auth crate: managed-account OAuth device flow (RFC 8628), token
//! store (0600 atomic files), region endpoints and managed account helpers.

pub mod device;
pub mod error;
pub mod flow;
pub mod managed;
pub mod provision;
pub mod region;
pub mod storage;
pub mod token;

pub use device::{
    DEFAULT_CLIENT_ID, DeviceAuthorization, DevicePollResult, OAuthFlowConfig, poll_device_token,
    request_device_authorization,
};
pub use error::AuthError;
pub use flow::{
    AuthCancel, DEFAULT_DEVICE_TIMEOUT_SECS, DeviceCodeCallback, LoginOptions, login_with_device,
    next_interval,
};
pub use managed::{
    ManagedAccount, ManagedQuota, ManagedQuotaUsages, ManagedStatus, ManagedUserInfo, PROVIDER_ID,
    TOKEN_SLOT, is_managed_provider,
};
pub use provision::{provision_provider_config, unprovision_provider_config};
pub use region::{Region, RegionProfile};
pub use storage::{TokenInfo, TokenStorage};
pub use token::{
    RefreshOptions, ensure_fresh_token, needs_refresh, refresh_access_token,
    refresh_threshold_secs, revoke_token,
};
