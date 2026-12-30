//! Token storage tests (spec 0029a): 0600 files, atomic replace, safe names.

use omnicode_auth::{AuthError, TokenInfo, TokenStorage};

fn token(access: &str) -> TokenInfo {
    TokenInfo {
        access_token: access.to_string(),
        refresh_token: "refresh-1".to_string(),
        expires_at: 1_900_000_000,
        scope: "openid".to_string(),
        token_type: "Bearer".to_string(),
        expires_in: 3600,
    }
}

#[test]
fn token_store_roundtrip_permissions_and_atomic_replace() {
    let dir = tempfile::tempdir().unwrap();
    let storage = TokenStorage::new(dir.path());
    assert_eq!(storage.load("omnicode").unwrap(), None);
    storage.save("omnicode", &token("tok-1")).unwrap();
    assert_eq!(storage.load("omnicode").unwrap(), Some(token("tok-1")));
    let path = storage.path_for("omnicode").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "token file must be 0600");
        let dir_mode = std::fs::metadata(storage.dir())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700, "credentials dir must be 0700");
    }
    // Atomic replace over an existing token.
    storage.save("omnicode", &token("tok-2")).unwrap();
    assert_eq!(storage.load("omnicode").unwrap(), Some(token("tok-2")));
    assert_eq!(storage.list().unwrap(), vec!["omnicode".to_string()]);
    storage.remove("omnicode").unwrap();
    assert_eq!(storage.load("omnicode").unwrap(), None);
    // Removing a missing token is a no-op.
    storage.remove("omnicode").unwrap();
}

#[test]
fn token_store_treats_corrupt_json_as_missing() {
    let dir = tempfile::tempdir().unwrap();
    let storage = TokenStorage::new(dir.path());
    storage.save("omnicode", &token("tok-1")).unwrap();
    std::fs::write(storage.path_for("omnicode").unwrap(), "not json").unwrap();
    assert_eq!(storage.load("omnicode").unwrap(), None);
    std::fs::write(
        storage.path_for("omnicode").unwrap(),
        r#"{"access_token":"","refresh_token":"r"}"#,
    )
    .unwrap();
    assert_eq!(storage.load("omnicode").unwrap(), None);
}

#[test]
fn token_store_rejects_unsafe_names() {
    let dir = tempfile::tempdir().unwrap();
    let storage = TokenStorage::new(dir.path());
    for name in ["", ".hidden", "..", "../escape", "a/b", "a\\b", "with\0nul"] {
        assert!(
            matches!(storage.load(name), Err(AuthError::InvalidTokenName(_))),
            "name {name:?} must be rejected"
        );
        assert!(matches!(
            storage.save(name, &token("x")),
            Err(AuthError::InvalidTokenName(_))
        ));
    }
}
