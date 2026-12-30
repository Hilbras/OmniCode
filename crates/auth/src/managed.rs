//! Managed OmniCode account: provider provisioning, API-key login, logout,
//! bearer token resolution and platform userinfo/usage endpoints.

use std::path::PathBuf;

use omnicode_egress::{CredentialStore, EgressClient, EgressPolicy, headers, with_bearer};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::device::OAuthFlowConfig;
use crate::error::AuthError;
use crate::flow::{LoginOptions, login_with_device};
use crate::provision::{is_local_url, provision_provider_config, unprovision_provider_config};
use crate::region::{self, Region};
use crate::storage::{TokenInfo, TokenStorage};
use crate::token::{RefreshOptions, ensure_fresh_token};

/// Managed provider id used in `config.toml` (`[providers."managed:omnicode"]`).
pub const PROVIDER_ID: &str = "managed:omnicode";
/// Compatibility alias accepted by runtime resolution.
pub const PROVIDER_ALIAS: &str = "omnicode";
/// Token storage slot (`<home>/credentials/omnicode.json`).
pub const TOKEN_SLOT: &str = "omnicode";

/// Whether `provider_id` names the managed OmniCode provider.
pub fn is_managed_provider(provider_id: &str) -> bool {
    provider_id == PROVIDER_ID || provider_id == PROVIDER_ALIAS
}

/// Lenient managed-platform userinfo (`GET /me`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedUserInfo {
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub user_level: i64,
    #[serde(default)]
    pub user_level_name: String,
    #[serde(default)]
    pub domain: i64,
    #[serde(default)]
    pub domain_name: String,
    #[serde(default)]
    pub goods_version: Option<i64>,
    #[serde(default)]
    pub global_id: Option<String>,
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub phone: Option<ManagedPhone>,
    #[serde(default)]
    pub created_time: Option<String>,
    #[serde(default)]
    pub last_login_time: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedPhone {
    #[serde(default)]
    pub country_code: String,
    #[serde(default)]
    pub number: String,
}

/// One quota window (`used_ratio` + optional reset timestamp).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QuotaEntry {
    pub used_ratio: f64,
    #[serde(default)]
    pub reset_time: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ManagedQuotaUsages {
    #[serde(default)]
    pub limit_5h: Option<QuotaEntry>,
    #[serde(default)]
    pub limit_7d: Option<QuotaEntry>,
    #[serde(default)]
    pub limit_month_total: Option<QuotaEntry>,
    #[serde(default)]
    pub limit_month_code: Option<QuotaEntry>,
}

/// Decoded `GET /usages` quota payload.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ManagedQuota {
    #[serde(default)]
    pub usages: ManagedQuotaUsages,
    /// Booster wallet object, passed through when present.
    #[serde(default)]
    pub booster_wallet: Option<Value>,
}

/// Credential presence/status view for the managed account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedStatus {
    pub region: Region,
    pub oauth_host: String,
    pub base_url: String,
    pub has_token: bool,
    pub has_api_key: bool,
}

/// A managed OmniCode account bound to a home directory and endpoint pair.
#[derive(Debug, Clone)]
pub struct ManagedAccount {
    pub home: PathBuf,
    pub region: Region,
    pub oauth_host: String,
    pub base_url: String,
    pub flow: OAuthFlowConfig,
    pub storage: TokenStorage,
}

impl ManagedAccount {
    /// Resolve region/endpoints from env, marker and defaults (`~/.omnicode`).
    pub fn new(home: impl Into<PathBuf>) -> Self {
        let home = home.into();
        let region = region::resolve_region(&home, None, None);
        Self::with_region(home, region)
    }

    /// Use an explicit region (env `OMNICODE_OAUTH_HOST`/`OMNICODE_BASE_URL`
    /// still override the profile endpoints).
    pub fn with_region(home: impl Into<PathBuf>, region: Region) -> Self {
        let home = home.into();
        let oauth_host = region::oauth_host_for(region, None);
        let base_url = region::base_url_for(region, None);
        let flow = OAuthFlowConfig::omnicode(oauth_host.clone());
        let storage = TokenStorage::new(&home);
        Self {
            home,
            region,
            oauth_host,
            base_url,
            flow,
            storage,
        }
    }

    /// Explicit OAuth + API endpoints (tests and internal tooling).
    pub fn with_endpoints(
        home: impl Into<PathBuf>,
        oauth_host: impl Into<String>,
        base_url: impl Into<String>,
    ) -> Self {
        let home = home.into();
        let oauth_host = oauth_host.into().trim_end_matches('/').to_string();
        let base_url = base_url.into().trim_end_matches('/').to_string();
        let region = region::region_for_oauth_host(&oauth_host).unwrap_or(Region::MainlandCn);
        let flow = OAuthFlowConfig::omnicode(oauth_host.clone());
        let storage = TokenStorage::new(&home);
        Self {
            home,
            region,
            oauth_host,
            base_url,
            flow,
            storage,
        }
    }

    /// Egress client matching the endpoint security (loopback/http endpoints
    /// use the local policy; production hosts use the strict policy).
    pub fn client(&self) -> Result<EgressClient, AuthError> {
        let policy = if is_local_url(&self.oauth_host) || is_local_url(&self.base_url) {
            EgressPolicy::local()
        } else {
            EgressPolicy::strict()
        };
        EgressClient::new(policy).map_err(|error| AuthError::Connection(error.to_string()))
    }

    /// Device-code login, token storage, API-key cleanup and config provisioning.
    pub async fn login_device(&self, options: LoginOptions) -> Result<TokenInfo, AuthError> {
        let client = self.client()?;
        let token = login_with_device(&client, &self.flow, &self.storage, options).await?;
        CredentialStore::new(&self.home)
            .remove(PROVIDER_ID)
            .map_err(|error| AuthError::Storage(error.to_string()))?;
        provision_provider_config(&self.home, &self.base_url)?;
        Ok(token)
    }

    /// Platform API-key login: stores the key in the credential store, clears
    /// any OAuth token and provisions the managed provider entry.
    pub fn login_api_key(&self, key: &str) -> Result<(), AuthError> {
        let key = key.trim();
        if key.is_empty() {
            return Err(AuthError::InvalidResponse(
                "API key must not be empty.".into(),
            ));
        }
        CredentialStore::new(&self.home)
            .set(PROVIDER_ID, key)
            .map_err(|error| AuthError::Storage(error.to_string()))?;
        self.storage.remove(TOKEN_SLOT)?;
        provision_provider_config(&self.home, &self.base_url)?;
        Ok(())
    }

    /// Clear the OAuth token, API key and managed provider configuration.
    /// Returns whether anything was present.
    pub fn logout(&self) -> Result<bool, AuthError> {
        let had_token = self.storage.load(TOKEN_SLOT)?.is_some();
        self.storage.remove(TOKEN_SLOT)?;
        let had_key = CredentialStore::new(&self.home).get(PROVIDER_ID).is_some();
        CredentialStore::new(&self.home)
            .remove(PROVIDER_ID)
            .map_err(|error| AuthError::Storage(error.to_string()))?;
        let removed_config = unprovision_provider_config(&self.home)?;
        Ok(had_token || had_key || removed_config)
    }

    /// Offline credential status (never exposes secret values).
    pub fn status(&self) -> Result<ManagedStatus, AuthError> {
        Ok(ManagedStatus {
            region: self.region,
            oauth_host: self.oauth_host.clone(),
            base_url: self.base_url.clone(),
            has_token: self.storage.load(TOKEN_SLOT)?.is_some(),
            has_api_key: CredentialStore::new(&self.home).get(PROVIDER_ID).is_some(),
        })
    }

    /// Resolve the bearer credential: a stored platform API key first, else
    /// the stored OAuth access token (refreshed when needed).
    pub async fn bearer(&self) -> Result<String, AuthError> {
        if let Some(key) = CredentialStore::new(&self.home).get(PROVIDER_ID) {
            return Ok(key);
        }
        let client = self.client()?;
        let token = ensure_fresh_token(
            &client,
            &self.flow,
            &self.storage,
            false,
            RefreshOptions::default(),
        )
        .await?;
        Ok(token.access_token)
    }

    /// Fetch managed user profile (`GET {base_url}/me`).
    pub async fn fetch_userinfo(&self) -> Result<ManagedUserInfo, AuthError> {
        let payload = self.get_managed("/me").await?;
        let info: ManagedUserInfo = serde_json::from_value(payload).map_err(|error| {
            AuthError::InvalidResponse(format!("invalid userinfo payload: {error}"))
        })?;
        if info.user_id.trim().is_empty() {
            return Err(AuthError::InvalidResponse(
                "userinfo payload missing user_id".into(),
            ));
        }
        Ok(info)
    }

    /// Fetch managed plan quota (`GET {base_url}/usages`).
    pub async fn fetch_usage(&self) -> Result<ManagedQuota, AuthError> {
        let payload = self.get_managed("/usages").await?;
        Ok(parse_quota(&payload))
    }

    async fn get_managed(&self, path: &str) -> Result<Value, AuthError> {
        let bearer = self.bearer().await?;
        let client = self.client()?;
        let mut request_headers = headers(&[("accept", "application/json")])
            .map_err(|error| AuthError::Connection(error.to_string()))?;
        request_headers = with_bearer(request_headers, &bearer)
            .map_err(|error| AuthError::Connection(error.to_string()))?;
        let url = format!("{}{}", self.base_url.trim_end_matches('/'), path);
        let response = client
            .get_json(&url, &request_headers)
            .await
            .map_err(|error| AuthError::Connection(error.to_string()))?;
        let payload: Value = serde_json::from_str(&response.body).unwrap_or(Value::Null);
        if response.status == 200 {
            return Ok(payload);
        }
        let detail = payload
            .get("message")
            .or_else(|| payload.get("error_description"))
            .or_else(|| payload.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if matches!(response.status, 401..=403) {
            return Err(AuthError::ManagedUnauthorized(if detail.is_empty() {
                format!("HTTP {}", response.status)
            } else {
                detail
            }));
        }
        Err(AuthError::Managed(format!(
            "managed endpoint returned HTTP {}{}",
            response.status,
            if detail.is_empty() {
                String::new()
            } else {
                format!(": {detail}")
            }
        )))
    }
}

fn parse_quota(payload: &Value) -> ManagedQuota {
    let usages = payload.get("usages");
    let entry = |key: &str| -> Option<QuotaEntry> {
        let value = usages?.get(key)?;
        if !value.is_object() {
            return None;
        }
        let ratio = value.get("used_ratio").and_then(|raw| match raw {
            Value::Number(number) => number.as_f64(),
            Value::String(text) => text.trim().parse::<f64>().ok(),
            _ => None,
        })?;
        let reset_time = value
            .get("reset_time")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        Some(QuotaEntry {
            used_ratio: ratio,
            reset_time,
        })
    };
    ManagedQuota {
        usages: ManagedQuotaUsages {
            limit_5h: entry("limit_5h"),
            limit_7d: entry("limit_7d"),
            limit_month_total: entry("limit_month_total"),
            limit_month_code: entry("limit_month_code"),
        },
        booster_wallet: payload
            .get("boosterWallet")
            .or_else(|| payload.get("booster_wallet"))
            .cloned()
            .filter(|value| !value.is_null()),
    }
}
