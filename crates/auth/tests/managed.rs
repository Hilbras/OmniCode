//! Managed account tests: API-key/device login, provisioning, logout, bearer,
//! userinfo and usage against a local mock HTTP server (spec 0029a).

mod common;

use common::serve;
use omnicode_auth::device::now_secs;
use omnicode_auth::{
    AuthError, LoginOptions, ManagedAccount, PROVIDER_ID, TokenInfo, TokenStorage,
};
use omnicode_config::read_file;
use omnicode_egress::CredentialStore;

fn save_valid_token(home: &std::path::Path, access: &str, expires_at: i64) {
    let storage = TokenStorage::new(home);
    storage
        .save(
            "omnicode",
            &TokenInfo {
                access_token: access.to_string(),
                refresh_token: "r1".to_string(),
                expires_at,
                scope: "openid".to_string(),
                token_type: "Bearer".to_string(),
                expires_in: 3_600,
            },
        )
        .unwrap();
}

#[test]
fn api_key_login_provisions_provider_and_logout_clears_everything() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let account =
        ManagedAccount::with_endpoints(home, "http://127.0.0.1:9", "http://127.0.0.1:9/v1");
    account.login_api_key("  sk-managed  ").unwrap();
    assert_eq!(
        CredentialStore::new(home).get(PROVIDER_ID).as_deref(),
        Some("sk-managed")
    );
    let config = read_file(&home.join("config.toml")).unwrap().unwrap();
    let entry = config.providers.get(PROVIDER_ID).expect("provider entry");
    assert_eq!(entry.base_url, "http://127.0.0.1:9/v1");
    assert_eq!(entry.auth, "bearer");
    assert_eq!(entry.wire.as_deref(), Some("openai-chat"));
    assert!(entry.allow_private_network);
    assert_eq!(config.model.provider, PROVIDER_ID);
    let status = account.status().unwrap();
    assert!(status.has_api_key);
    assert!(!status.has_token);

    assert!(account.logout().unwrap());
    assert!(CredentialStore::new(home).get(PROVIDER_ID).is_none());
    let config = read_file(&home.join("config.toml")).unwrap().unwrap();
    assert!(!config.providers.contains_key(PROVIDER_ID));
    assert_eq!(config.model.provider, "anthropic");
    assert!(config.model.model.is_empty());
    assert!(!account.logout().unwrap(), "second logout is a no-op");
}

#[tokio::test]
async fn device_login_provisions_provider_and_stores_token_then_logout() {
    let server = serve(|request| {
        match request.path.as_str() {
        "/api/oauth/device_authorization" => (
            200,
            r#"{"user_code":"CODE-1","device_code":"dev-1","verification_uri":"https://verify.test","verification_uri_complete":"https://verify.test?code=CODE-1","expires_in":600,"interval":1}"#.into(),
        ),
        "/api/oauth/token" => (
            200,
            r#"{"access_token":"tok-a","refresh_token":"tok-r","expires_in":3600,"token_type":"Bearer","scope":"openid"}"#.into(),
        ),
        _ => (404, "{}".into()),
    }
    });
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let account =
        ManagedAccount::with_endpoints(home, server.base.clone(), format!("{}/v1", server.base));
    let token = account.login_device(LoginOptions::default()).await.unwrap();
    assert_eq!(token.access_token, "tok-a");
    assert!(TokenStorage::new(home).load("omnicode").unwrap().is_some());
    let config = read_file(&home.join("config.toml")).unwrap().unwrap();
    assert_eq!(
        config.providers[PROVIDER_ID].base_url,
        format!("{}/v1", server.base)
    );
    assert!(config.providers[PROVIDER_ID].allow_private_network);
    assert_eq!(config.model.provider, PROVIDER_ID);

    assert!(account.logout().unwrap());
    assert!(TokenStorage::new(home).load("omnicode").unwrap().is_none());
    assert!(
        !read_file(&home.join("config.toml"))
            .unwrap()
            .unwrap()
            .providers
            .contains_key(PROVIDER_ID)
    );
}

#[tokio::test]
async fn bearer_prefers_api_key_and_refreshes_expired_oauth_token() {
    let server = serve(|request| {
        match request.path.as_str() {
        "/api/oauth/token" => (
            200,
            r#"{"access_token":"tok-new","refresh_token":"r2","expires_in":3600,"token_type":"Bearer","scope":"openid"}"#.into(),
        ),
        _ => (404, "{}".into()),
    }
    });
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let account =
        ManagedAccount::with_endpoints(home, server.base.clone(), format!("{}/v1", server.base));
    save_valid_token(home, "tok-old", now_secs() + 10);
    let bearer = account.bearer().await.unwrap();
    assert_eq!(bearer, "tok-new", "expired token is refreshed");
    assert_eq!(
        TokenStorage::new(home)
            .load("omnicode")
            .unwrap()
            .unwrap()
            .access_token,
        "tok-new"
    );
    let refresh = server
        .requests
        .lock()
        .unwrap()
        .iter()
        .find(|request| request.path == "/api/oauth/token")
        .cloned()
        .expect("refresh request");
    assert_eq!(refresh.form("refresh_token").as_deref(), Some("r1"));

    CredentialStore::new(home)
        .set(PROVIDER_ID, "sk-managed")
        .unwrap();
    assert_eq!(account.bearer().await.unwrap(), "sk-managed");
}

#[tokio::test]
async fn userinfo_and_usage_decode_and_map_auth_errors() {
    let server = serve(|request| {
        match request.path.as_str() {
        "/coding/v1/me" => (
            200,
            r#"{"user_id":"u_123","nickname":"moonwalker","status":"USER_STATUS_NORMAL","region":"REGION_CN","user_level":30,"user_level_name":"Vivace","domain":1,"domain_name":"DOMAIN_EXAMPLE","email":"user@example.com","phone":{"country_code":"86","number":"176****0000"},"created_time":"2026-06-11T13:26:47Z"}"#.into(),
        ),
        "/coding/v1/usages" => (
            200,
            r#"{"usages":{"limit_5h":{"used_ratio":0.25,"reset_time":"2026-12-30T06:00:00Z"},"limit_7d":{"used_ratio":"0.5"},"limit_month_total":{"used_ratio":0.1}},"boosterWallet":{"balance":{"type":"BOOSTER","amount":1000000,"amountLeft":250000}}}"#.into(),
        ),
        "/coding/v1/unauthorized" => (401, r#"{"message":"token expired"}"#.into()),
        _ => (404, "{}".into()),
    }
    });
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let account = ManagedAccount::with_endpoints(
        home,
        server.base.clone(),
        format!("{}/coding/v1", server.base),
    );
    save_valid_token(home, "tok-a", now_secs() + 3_000);

    let info = account.fetch_userinfo().await.unwrap();
    assert_eq!(info.user_id, "u_123");
    assert_eq!(info.nickname, "moonwalker");
    assert_eq!(info.user_level_name, "Vivace");
    assert_eq!(info.email.as_deref(), Some("user@example.com"));
    assert_eq!(info.phone.unwrap().country_code, "86");

    let quota = account.fetch_usage().await.unwrap();
    assert_eq!(quota.usages.limit_5h.as_ref().unwrap().used_ratio, 0.25);
    assert_eq!(
        quota
            .usages
            .limit_5h
            .as_ref()
            .unwrap()
            .reset_time
            .as_deref(),
        Some("2026-12-30T06:00:00Z")
    );
    assert_eq!(quota.usages.limit_7d.as_ref().unwrap().used_ratio, 0.5);
    assert_eq!(
        quota.usages.limit_month_total.as_ref().unwrap().used_ratio,
        0.1
    );
    assert!(quota.usages.limit_month_code.is_none());
    assert!(quota.booster_wallet.is_some());

    {
        let requests = server.requests.lock().unwrap();
        assert!(
            requests
                .iter()
                .all(|request| request.header("authorization") == Some("Bearer tok-a")),
            "managed calls must carry the bearer token"
        );
    }

    let unauthorized = serve(|_| (401, r#"{"message":"token expired"}"#.into()));
    let account = ManagedAccount::with_endpoints(
        home,
        unauthorized.base.clone(),
        format!("{}/coding/v1", unauthorized.base),
    );
    let err = account.fetch_userinfo().await.unwrap_err();
    assert!(
        matches!(err, AuthError::ManagedUnauthorized(ref message) if message == "token expired"),
        "{err:?}"
    );
}
