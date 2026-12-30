//! Device flow, refresh and revoke tests against a local mock HTTP server.

mod common;

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use common::{Request, serve};
use omnicode_auth::device::now_secs;
use omnicode_auth::{
    AuthError, DEFAULT_CLIENT_ID, DeviceAuthorization, DevicePollResult, LoginOptions,
    OAuthFlowConfig, RefreshOptions, TokenInfo, TokenStorage, ensure_fresh_token,
    login_with_device, needs_refresh, next_interval, poll_device_token, refresh_access_token,
    revoke_token,
};
use omnicode_egress::{EgressClient, EgressPolicy};

fn client() -> EgressClient {
    EgressClient::new(EgressPolicy::local()).unwrap()
}

fn device_auth_body(device_code: &str, interval: u64) -> String {
    format!(
        r#"{{"user_code":"ABCD-1234","device_code":"{device_code}","verification_uri":"https://verify.test/device","verification_uri_complete":"https://verify.test/device?code=ABCD-1234","expires_in":600,"interval":{interval}}}"#
    )
}

fn token_body(access: &str, refresh: &str) -> String {
    format!(
        r#"{{"access_token":"{access}","refresh_token":"{refresh}","expires_in":3600,"token_type":"Bearer","scope":"openid"}}"#
    )
}

#[tokio::test]
async fn device_flow_happy_path_requests_code_polls_and_stores_token() {
    let server = serve(|request| match request.path.as_str() {
        "/api/oauth/device_authorization" => (200, device_auth_body("dev-1", 1)),
        "/api/oauth/token" => (200, token_body("tok-a", "tok-r")),
        _ => (404, r#"{"message":"not found"}"#.into()),
    });
    let flow = OAuthFlowConfig::omnicode(server.base.clone());
    let storage = TokenStorage::new(tempfile::tempdir().unwrap().path());
    let seen: Arc<Mutex<Option<DeviceAuthorization>>> = Arc::new(Mutex::new(None));
    let seen_cb = seen.clone();
    let options = LoginOptions {
        on_device_code: Some(Arc::new(move |auth: &DeviceAuthorization| {
            *seen_cb.lock().unwrap() = Some(auth.clone());
        })),
        ..Default::default()
    };
    let token = login_with_device(&client(), &flow, &storage, options)
        .await
        .unwrap();
    assert_eq!(token.access_token, "tok-a");
    assert_eq!(token.refresh_token, "tok-r");
    assert_eq!(token.scope, "openid");
    assert!(token.expires_at >= now_secs() + 3500);
    let seen = seen.lock().unwrap().clone().unwrap();
    assert_eq!(seen.user_code, "ABCD-1234");
    assert!(seen.verification_uri_complete.contains("ABCD-1234"));
    let stored = storage.load("omnicode").unwrap().unwrap();
    assert_eq!(stored.access_token, "tok-a");

    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let auth = &requests[0];
    assert_eq!(auth.method, "POST");
    assert_eq!(auth.form("client_id").as_deref(), Some(DEFAULT_CLIENT_ID));
    assert!(
        auth.header("content-type")
            .is_some_and(|value| value.starts_with("application/x-www-form-urlencoded")),
        "{:?}",
        auth.header("content-type")
    );
    let poll = &requests[1];
    assert_eq!(poll.form("device_code").as_deref(), Some("dev-1"));
    assert_eq!(
        poll.form("grant_type").as_deref(),
        Some("urn:ietf:params:oauth:grant-type:device_code")
    );
    assert_eq!(poll.form("client_id").as_deref(), Some(DEFAULT_CLIENT_ID));
}

#[tokio::test]
async fn device_poll_results_and_interval_rules() {
    let server = serve(|request| {
        let code = request.form("device_code").unwrap_or_default();
        match code.as_str() {
            "pending" => (
                400,
                r#"{"error":"authorization_pending","error_description":"waiting"}"#.into(),
            ),
            "slow" => (400, r#"{"error":"slow_down"}"#.into()),
            "expired" => (400, r#"{"error":"expired_token"}"#.into()),
            "denied" => (
                400,
                r#"{"error":"access_denied","error_description":"user denied"}"#.into(),
            ),
            "broken" => (500, r#"{"error":"server_error"}"#.into()),
            _ => (400, r#"{"error":"bogus"}"#.into()),
        }
    });
    let flow = OAuthFlowConfig::omnicode(server.base.clone());
    let client = client();
    let pending = poll_device_token(&client, &flow, "pending").await.unwrap();
    assert!(matches!(
        pending,
        DevicePollResult::Pending { ref error_code, ref description }
            if error_code == "authorization_pending" && description == "waiting"
    ));
    let slow = poll_device_token(&client, &flow, "slow").await.unwrap();
    assert!(matches!(
        slow,
        DevicePollResult::Pending { ref error_code, .. } if error_code == "slow_down"
    ));
    assert!(matches!(
        poll_device_token(&client, &flow, "expired").await.unwrap(),
        DevicePollResult::Expired
    ));
    assert!(matches!(
        poll_device_token(&client, &flow, "denied").await.unwrap(),
        DevicePollResult::Denied { ref description } if description == "user denied"
    ));
    assert!(matches!(
        poll_device_token(&client, &flow, "broken").await,
        Err(AuthError::OAuth(_))
    ));
    assert_eq!(next_interval(5, "slow_down"), 10);
    assert_eq!(next_interval(10, "slow_down"), 15);
    assert_eq!(next_interval(5, "authorization_pending"), 5);
}

#[tokio::test]
async fn device_login_denied_expired_cancel_and_timeout() {
    let denied = serve(|request| match request.path.as_str() {
        "/api/oauth/device_authorization" => (200, device_auth_body("dev-denied", 1)),
        "/api/oauth/token" => (
            400,
            r#"{"error":"access_denied","error_description":"nope"}"#.into(),
        ),
        _ => (404, "{}".into()),
    });
    let flow = OAuthFlowConfig::omnicode(denied.base.clone());
    let storage = TokenStorage::new(tempfile::tempdir().unwrap().path());
    let err = login_with_device(&client(), &flow, &storage, LoginOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(err, AuthError::AccessDenied(message) if message == "nope"));
    assert!(storage.load("omnicode").unwrap().is_none());

    let expired = serve(|request| match request.path.as_str() {
        "/api/oauth/device_authorization" => (200, device_auth_body("dev-expired", 1)),
        "/api/oauth/token" => (400, r#"{"error":"expired_token"}"#.into()),
        _ => (404, "{}".into()),
    });
    let flow = OAuthFlowConfig::omnicode(expired.base.clone());
    let err = login_with_device(&client(), &flow, &storage, LoginOptions::default())
        .await
        .unwrap_err();
    assert_eq!(err, AuthError::DeviceCodeExpired);

    // Pre-cancelled and zero-timeout flows never touch the network.
    let untouched = serve(|_| (500, "{}".into()));
    let flow = OAuthFlowConfig::omnicode(untouched.base.clone());
    let cancel = omnicode_auth::AuthCancel::new();
    cancel.cancel();
    let options = LoginOptions {
        cancel,
        ..Default::default()
    };
    let err = login_with_device(&client(), &flow, &storage, options)
        .await
        .unwrap_err();
    assert_eq!(err, AuthError::Cancelled);
    let options = LoginOptions {
        timeout_secs: 0,
        ..Default::default()
    };
    let err = login_with_device(&client(), &flow, &storage, options)
        .await
        .unwrap_err();
    assert_eq!(err, AuthError::DeviceCodeTimeout);
    assert!(untouched.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn refresh_revoke_and_freshness() {
    let attempts = Arc::new(AtomicU64::new(0));
    let attempts_handler = attempts.clone();
    let server = serve(move |request: &Request| match request.path.as_str() {
        "/api/oauth/token" => {
            let refresh = request.form("refresh_token").unwrap_or_default();
            match refresh.as_str() {
                "good" => (200, token_body("tok-refreshed", "refresh-2")),
                "unauthorized" => (
                    401,
                    r#"{"error":"invalid_grant","error_description":"revoked"}"#.into(),
                ),
                "flaky" => {
                    if attempts_handler.fetch_add(1, Ordering::SeqCst) == 0 {
                        (500, r#"{"error":"temporarily_unavailable"}"#.into())
                    } else {
                        (200, token_body("tok-flaky", "refresh-2"))
                    }
                }
                _ => (400, r#"{"error":"invalid_request"}"#.into()),
            }
        }
        "/api/oauth/revoke" => (200, "{}".into()),
        _ => (404, "{}".into()),
    });
    let flow = OAuthFlowConfig::omnicode(server.base.clone());
    let client = client();
    let now = now_secs();
    let fresh = TokenInfo {
        access_token: "a".into(),
        refresh_token: "good".into(),
        expires_at: now + 3_000,
        scope: String::new(),
        token_type: "Bearer".into(),
        expires_in: 3_600,
    };
    assert!(!needs_refresh(&fresh, now));
    let stale = TokenInfo {
        expires_at: now + 100,
        ..fresh.clone()
    };
    assert!(needs_refresh(&stale, now));
    assert!(!needs_refresh(
        &TokenInfo {
            expires_at: 0,
            ..fresh.clone()
        },
        now
    ));

    let refreshed = refresh_access_token(&client, &flow, "good", RefreshOptions::default(), now)
        .await
        .unwrap();
    assert_eq!(refreshed.access_token, "tok-refreshed");
    assert_eq!(refreshed.refresh_token, "refresh-2");
    let err = refresh_access_token(
        &client,
        &flow,
        "unauthorized",
        RefreshOptions::default(),
        now,
    )
    .await
    .unwrap_err();
    assert!(matches!(err, AuthError::Unauthorized(message) if message == "revoked"));
    let retry = RefreshOptions {
        max_attempts: 2,
        base_delay_ms: 0,
    };
    let flaky = refresh_access_token(&client, &flow, "flaky", retry, now)
        .await
        .unwrap();
    assert_eq!(flaky.access_token, "tok-flaky");
    assert_eq!(attempts.load(Ordering::SeqCst), 2);

    revoke_token(&client, &flow, "refresh-2", Some("refresh_token"))
        .await
        .unwrap();
    let revoke = server
        .requests
        .lock()
        .unwrap()
        .iter()
        .find(|request| request.path == "/api/oauth/revoke")
        .cloned()
        .expect("revoke request");
    assert_eq!(revoke.form("token").as_deref(), Some("refresh-2"));
    assert_eq!(
        revoke.form("token_type_hint").as_deref(),
        Some("refresh_token")
    );

    let storage = TokenStorage::new(tempfile::tempdir().unwrap().path());
    let missing = ensure_fresh_token(&client, &flow, &storage, false, RefreshOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(missing, AuthError::MissingToken(_)));
    let mut stored = stale;
    stored.refresh_token = "good".into();
    storage.save("omnicode", &stored).unwrap();
    let fresh_token =
        ensure_fresh_token(&client, &flow, &storage, false, RefreshOptions::default())
            .await
            .unwrap();
    assert_eq!(fresh_token.access_token, "tok-refreshed");
    assert_eq!(
        storage.load("omnicode").unwrap().unwrap().access_token,
        "tok-refreshed"
    );
}
