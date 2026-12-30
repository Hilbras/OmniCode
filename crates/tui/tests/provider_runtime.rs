//! Provider runtime tests: local mock server for /models, catalog and registry
//! import, credential resolution, wire inference and local-endpoint egress.

use std::sync::{Arc, Mutex};

use omnicode_config::ProviderEntry;
use omnicode_tui::provider_runtime as rt;
use omnicode_tui::state::AppState;

type Handler = Arc<dyn Fn(String) -> String + Send + Sync>;

/// Tiny HTTP mock: returns a handler response for each request (and records requests).
fn serve(handler: Handler) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let handler = handler.clone();
            let seen = seen_clone.clone();
            std::thread::spawn(move || {
                use std::io::{Read, Write};
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut head_end = None;
                while let Ok(n) = stream.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if head_end.is_none() {
                        head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
                    }
                    if let Some(end) = head_end {
                        let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                        let cl = head
                            .lines()
                            .find_map(|l| {
                                l.strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if buf.len() >= end + cl {
                            break;
                        }
                    }
                }
                let request = String::from_utf8_lossy(&buf).to_string();
                seen.lock().unwrap().push(request.clone());
                let response = handler(request);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            });
        }
    });
    (format!("http://{addr}"), seen)
}

fn json_response(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
}

fn state_with_local_provider(dir: &std::path::Path, base_url: &str, id: &str) -> AppState {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut state = AppState::load(home, work);
    state.config.providers.insert(
        id.into(),
        ProviderEntry {
            base_url: base_url.to_string(),
            auth: "bearer".into(),
            header: None,
            api_key_env: None,
            api_key_envs: Vec::new(),
            models: vec!["seed-model".into()],
            wire: Some("openai-chat".into()),
            allow_private_network: true,
            source_url: None,
            custom_headers: Default::default(),
        },
    );
    state.save_config();
    state
}

#[test]
fn discovery_lists_models_and_refresh_merges_them() {
    let (base, seen) = serve(Arc::new(|_| {
        json_response(r#"{"data":[{"id":"gpt-a"},{"id":"gpt-b"},{"id":"seed-model"}]}"#)
    }));
    let dir = tempfile::tempdir().unwrap();
    let mut state = state_with_local_provider(dir.path(), &format!("{base}/v1"), "local");
    let models = rt::discover_models(&state, "local").unwrap();
    assert_eq!(models, vec!["gpt-a", "gpt-b", "seed-model"]);
    let count = rt::refresh_provider_models(&mut state, "local").unwrap();
    assert_eq!(count, 3);
    assert_eq!(
        state.config.providers["local"].models,
        vec!["seed-model", "gpt-a", "gpt-b"]
    );
    let req = seen.lock().unwrap()[0].clone();
    assert!(req.contains("GET /v1/models"), "{req}");
}

#[test]
fn registry_import_parses_api_json_and_groups_by_source_url() {
    let registry = r#"{
        "acme": {"id":"acme","name":"Acme AI","api":"https://api.acme.test/v1","type":"openai","env":["ACME_API_KEY"],
                 "models":{"fast":{"id":"acme-fast"},"smart":{"id":"acme-smart"}}},
        "claude-gw": {"id":"claude-gw","name":"Claude GW","api":"https://gw.acme.test/v1","type":"anthropic",
                 "models":{"c1":{"id":"claude-sonnet-4-5"}}}
    }"#;
    let (base, seen) = serve(Arc::new(move |_| json_response(registry)));
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut state = AppState::load(home, work);
    // Local mock is plain http on loopback → allowed by parse_base_url.
    unsafe { std::env::set_var("OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP", "1") };
    let count =
        rt::import_registry(&mut state, &format!("{base}/api.json"), Some("reg-token")).unwrap();
    assert_eq!(count, 2);
    let acme = &state.config.providers["acme"];
    assert_eq!(acme.models, vec!["acme-fast", "acme-smart"]);
    assert_eq!(acme.wire.as_deref(), Some("openai-chat"));
    assert_eq!(
        acme.source_url.as_deref(),
        Some(format!("{base}/api.json").as_str())
    );
    let gw = &state.config.providers["claude-gw"];
    assert_eq!(gw.wire.as_deref(), Some("anthropic"));
    assert_eq!(gw.auth, "api_key");
    assert_eq!(gw.models, vec!["claude-sonnet-4-5"]);
    // Registry token stored once per provider.
    let creds = std::fs::read_to_string(state.home.join("credentials.json")).unwrap();
    assert!(creds.contains("reg-token"), "{creds}");
    let req = seen.lock().unwrap()[0].clone();
    assert!(
        req.to_ascii_lowercase()
            .contains("authorization: bearer reg-token"),
        "{req}"
    );
    // Manager shows a single grouped row for both providers.
    let rows = state.provider_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].provider_ids.len(), 2);
    assert_eq!(
        rows[0].label,
        format!("{}/api.json", base.trim_start_matches("http://"))
    );
}

#[test]
fn provider_wire_auth_and_credential_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut state = AppState::load(home, work);
    // Default builtin auth styles come from the shared preset table.
    for (id, url, wire, auth, header) in [
        (
            "anthropic",
            "https://api.anthropic.com",
            "anthropic",
            "api_key",
            None,
        ),
        (
            "gemini",
            "https://generativelanguage.googleapis.com/v1beta",
            "google-genai",
            "custom_header",
            Some("x-goog-api-key"),
        ),
        (
            "openai",
            "https://api.openai.com/v1",
            "openai-chat",
            "bearer",
            None,
        ),
    ] {
        rt::apply_provider(
            &mut state,
            rt::AppliedProvider {
                id,
                base_url: url.into(),
                wire: omnicode_providers::presets::preset(id).unwrap().wire,
                api_key: "sk-x",
                models: &["m".into()],
                api_key_env: None,
                source_url: None,
            },
        )
        .unwrap();
        let e = &state.config.providers[id];
        assert_eq!(e.wire.as_deref(), Some(wire), "{id}");
        assert_eq!(e.auth, auth, "{id}");
        assert_eq!(e.header.as_deref(), header, "{id}");
    }
    // API key resolves from the credential store.
    let e = state.config.providers["anthropic"].clone();
    assert_eq!(
        rt::api_key_for(&state, "anthropic", &e).as_deref(),
        Some("sk-x")
    );
    // Legacy alias resolves the same preset.
    assert!(omnicode_providers::preset("google-gemini").is_some());
    assert!(omnicode_providers::preset("xai-grok").is_some());
}

#[test]
fn local_endpoint_auto_allows_private_network_and_raw_google_url_is_normalized() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut state = AppState::load(home, work);
    rt::apply_provider(
        &mut state,
        rt::AppliedProvider {
            id: "ollama",
            base_url: "http://127.0.0.1:11434/v1".into(),
            wire: omnicode_providers::Wire::OpenAiChat,
            api_key: "",
            models: &[],
            api_key_env: None,
            source_url: None,
        },
    )
    .unwrap();
    assert!(state.config.providers["ollama"].allow_private_network);
    // Google base URL + model => streamGenerateContent URL.
    let e = ProviderEntry {
        base_url: "https://generativelanguage.googleapis.com".into(),
        auth: "custom_header".into(),
        header: Some("x-goog-api-key".into()),
        wire: Some("google-genai".into()),
        ..Default::default()
    };
    let cfg = rt::provider_config(&state, "gemini", &e);
    assert_eq!(cfg.wire, omnicode_providers::Wire::GoogleGenAi);
    assert_eq!(cfg.header.as_deref(), Some("x-goog-api-key"));
}

#[test]
fn remove_provider_clears_active_model_alias_and_credential() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut state = AppState::load(home, work);
    rt::apply_provider(
        &mut state,
        rt::AppliedProvider {
            id: "openai",
            base_url: "https://api.openai.com/v1".into(),
            wire: omnicode_providers::Wire::OpenAiChat,
            api_key: "sk-remove",
            models: &["gpt-5".into()],
            api_key_env: None,
            source_url: None,
        },
    )
    .unwrap();
    state.model_alias = "openai/gpt-5".into();
    state.save_config();
    rt::remove_provider(&mut state, "openai");
    assert!(!state.config.providers.contains_key("openai"));
    assert!(state.model_alias.is_empty());
    let creds = std::fs::read_to_string(state.home.join("credentials.json")).unwrap();
    assert!(!creds.contains("sk-remove"), "{creds}");
}
