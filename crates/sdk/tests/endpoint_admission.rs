//! Provider endpoint admission (spec 0029b): reject credentials in URLs and
//! public plaintext HTTP unless `OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP=1`.
//!
//! Single test in this binary so process env mutation cannot race.

use omnicode_config::Config;
use omnicode_sdk::runtime_config::resolve_runtime;

struct EnvGuard(Option<String>);

impl EnvGuard {
    fn capture() -> Self {
        Self(std::env::var("OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP").ok())
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        // SAFETY: single test in this binary.
        unsafe {
            match &self.0 {
                Some(value) => std::env::set_var("OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP", value),
                None => std::env::remove_var("OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP"),
            }
        }
    }
}

fn config(base_url: &str) -> Config {
    omnicode_config::parse_toml(&format!(
        r#"
[model]
provider = "p"
model = "p/m"

[providers.p]
base_url = "{base_url}"
auth = "none"
wire = "openai-chat"
allow_private_network = true
"#
    ))
    .unwrap()
}

#[test]
fn endpoint_admission_rules_and_env_override() {
    let _guard = EnvGuard::capture();
    // SAFETY: single test in this binary.
    unsafe { std::env::remove_var("OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP") };
    let home = tempfile::tempdir().unwrap();

    let err = resolve_runtime(
        &config("https://user:secret@api.example.com/v1"),
        home.path(),
        "p/m",
    )
    .unwrap_err();
    assert!(
        err.message.contains("username or password"),
        "{}",
        err.message
    );

    let err =
        resolve_runtime(&config("http://api.example.com/v1"), home.path(), "p/m").unwrap_err();
    assert!(err.message.contains("must be https"), "{}", err.message);

    // Only the exact value "1" opts into public plaintext HTTP.
    // SAFETY: single test in this binary.
    unsafe { std::env::set_var("OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP", "true") };
    assert!(resolve_runtime(&config("http://api.example.com/v1"), home.path(), "p/m").is_err());
    // SAFETY: single test in this binary.
    unsafe { std::env::set_var("OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP", "1") };
    assert!(resolve_runtime(&config("http://api.example.com/v1"), home.path(), "p/m").is_ok());
    // SAFETY: single test in this binary.
    unsafe { std::env::remove_var("OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP") };

    // Local HTTP and public HTTPS are accepted without the override.
    assert!(resolve_runtime(&config("http://127.0.0.1:11434/v1"), home.path(), "p/m").is_ok());
    assert!(resolve_runtime(&config("http://localhost:8080/v1"), home.path(), "p/m").is_ok());
    assert!(resolve_runtime(&config("https://api.example.com/v1"), home.path(), "p/m").is_ok());

    // Invalid URL and non-http schemes are rejected with clear reasons.
    assert!(resolve_runtime(&config("ftp://api.example.com/v1"), home.path(), "p/m").is_err());
    assert!(resolve_runtime(&config("not a url"), home.path(), "p/m").is_err());
}
