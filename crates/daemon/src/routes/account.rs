//! Managed-account routes (WEB-03): status, API-key login, device login
//! polling, logout, userinfo and plan usage. Secrets never appear in responses
//! or logs; device login runs in the background and is polled by id.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as AxumPath, State};
use axum::response::Response;
use axum::{Extension, Json};
use omnicode_auth::{DeviceAuthorization, LoginOptions, ManagedAccount};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{
    AccountLoginView, AccountLogoutResponse, AccountStatusResponse, AccountUsageResponse,
    AccountUserInfoResponse,
};
use crate::routes::require;
use crate::state::{AccountLoginState, DaemonState};

fn auth_error(error: omnicode_auth::AuthError) -> ApiError {
    ApiError::new(ApiErrorCode::InvalidRequest, error.to_string())
}

fn status_view(account: &ManagedAccount) -> Result<AccountStatusResponse, ApiError> {
    let status = account.status().map_err(auth_error)?;
    Ok(AccountStatusResponse {
        region: status.region.as_str().to_string(),
        oauth_host: status.oauth_host,
        base_url: status.base_url,
        has_token: status.has_token,
        has_api_key: status.has_api_key,
    })
}

fn login_view(state: &AccountLoginState) -> AccountLoginView {
    AccountLoginView {
        login_id: state.login_id.clone(),
        status: state.status.clone(),
        user_code: state.user_code.clone(),
        verification_uri: state.verification_uri.clone(),
        verification_uri_complete: state.verification_uri_complete.clone(),
        expires_in: state.expires_in,
        error: state.error.clone(),
    }
}

/// `GET /api/v1/account` (read): managed-account credential presence.
pub async fn status(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let account = ManagedAccount::new(&state.home);
    match status_view(&account) {
        Ok(view) => envelope::ok(view, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/account/logout` (interactive).
pub async fn logout(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let account = ManagedAccount::new(&state.home);
    match account.logout() {
        Ok(removed) => envelope::ok(
            AccountLogoutResponse {
                logged_out: removed,
            },
            &req_id.0,
        ),
        Err(error) => auth_error(error).response(&req_id.0),
    }
}

/// Body of `POST /api/v1/account/login/api-key`.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApiKeyBody {
    pub api_key: String,
}

/// `POST /api/v1/account/login/api-key` (interactive).
pub async fn login_api_key(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    payload: Result<Json<ApiKeyBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let account = ManagedAccount::new(&state.home);
    if let Err(error) = account.login_api_key(&body.api_key) {
        return auth_error(error).response(&req_id.0);
    }
    match status_view(&account) {
        Ok(view) => envelope::ok(view, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/account/login/device` (interactive): begin device login.
pub async fn login_device_start(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let login_id = format!("login-{}", crate::state::now_ms());
    let initial = AccountLoginState {
        login_id: login_id.clone(),
        status: "pending".to_string(),
        user_code: None,
        verification_uri: None,
        verification_uri_complete: None,
        expires_in: None,
        error: None,
    };
    {
        let mut guard = state
            .account_login
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *guard = Some(initial.clone());
    }
    let callback_state = state.clone();
    let callback_id = login_id.clone();
    let options = LoginOptions {
        on_device_code: Some(Arc::new(move |auth: &DeviceAuthorization| {
            let mut guard = callback_state
                .account_login
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(current) = guard.as_mut()
                && current.login_id == callback_id
            {
                current.user_code = Some(auth.user_code.clone());
                current.verification_uri = Some(auth.verification_uri.clone());
                current.verification_uri_complete = Some(auth.verification_uri_complete.clone());
                current.expires_in = auth.expires_in;
            }
        })),
        ..Default::default()
    };
    let task_state = state.clone();
    let task_id = login_id.clone();
    let account = ManagedAccount::new(&state.home);
    tokio::spawn(async move {
        let result = account.login_device(options).await;
        let mut guard = task_state
            .account_login
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(current) = guard.as_mut()
            && current.login_id == task_id
        {
            match result {
                Ok(_) => current.status = "complete".to_string(),
                Err(error) => {
                    current.status = "failed".to_string();
                    current.error = Some(error.to_string());
                }
            }
        }
    });
    envelope::ok(login_view(&initial), &req_id.0)
}

/// `GET /api/v1/account/login/{id}` (interactive): poll a device login.
pub async fn login_status(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let guard = state
        .account_login
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    match guard.as_ref().filter(|login| login.login_id == id) {
        Some(login) => envelope::ok(login_view(login), &req_id.0),
        None => ApiError::new(ApiErrorCode::NotFound, format!("unknown login '{id}'"))
            .response(&req_id.0),
    }
}

/// `GET /api/v1/account/userinfo` (read).
pub async fn userinfo(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let account = ManagedAccount::new(&state.home);
    match account.fetch_userinfo().await {
        Ok(info) => envelope::ok(
            AccountUserInfoResponse {
                user_id: info.user_id,
                nickname: info.nickname,
                status: info.status,
                region: info.region,
                user_level: info.user_level,
                user_level_name: info.user_level_name,
                domain: info.domain,
                domain_name: info.domain_name,
                email: info.email,
                username: info.username,
            },
            &req_id.0,
        ),
        Err(error) => auth_error(error).response(&req_id.0),
    }
}

/// `GET /api/v1/account/usage` (read).
pub async fn usage(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let account = ManagedAccount::new(&state.home);
    match account.fetch_usage().await {
        Ok(quota) => envelope::ok(
            AccountUsageResponse {
                usages: serde_json::to_value(&quota.usages).unwrap_or(serde_json::Value::Null),
                booster_wallet: quota.booster_wallet,
            },
            &req_id.0,
        ),
        Err(error) => auth_error(error).response(&req_id.0),
    }
}
