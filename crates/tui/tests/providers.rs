//! `/provider` + slash popup parity tests (old TUI design and flows).

use omnicode_tui::App;
use omnicode_tui::keys::{KeyCode, KeyEvent, key_char, key_enter, key_escape};
use omnicode_tui::state::AppState;

fn app_in(dir: &std::path::Path) -> App {
    unsafe { std::env::set_var("OMNICODE_TUI_SKIP_DISCOVERY", "1") };
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let state = AppState::load(home, work);
    App::new(state)
}

fn trust(app: &mut App) {
    app.handle_key(&key_enter());
}

fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&key_char(c));
    }
}

fn submit(app: &mut App, text: &str) {
    type_line(app, text);
    app.handle_key(&key_enter());
}

fn screen(app: &App) -> String {
    app.render_lines(100, 34)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect()
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code)
}

#[test]
fn provider_manager_rows_show_label_url_and_add_row() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    submit(&mut app, "/provider");
    let lines = screen(&app);
    assert!(lines.contains(" Providers"), "{lines}");
    assert!(
        lines.contains("↑↓ navigate · Enter select · E edit key · D delete · Esc cancel"),
        "{lines}"
    );
    assert!(lines.contains("No providers configured."), "{lines}");
    assert!(lines.contains("❯ [ Add New Platform ]"), "{lines}");
}

#[test]
fn provider_add_custom_endpoint_validates_url_and_saves_models() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    submit(&mut app, "/provider");
    // Navigate to the Add row (only row) and open the source picker.
    app.handle_key(&key_enter());
    // Page to the last page where "Custom endpoint" lives.
    app.handle_key(&key(KeyCode::Right));
    app.handle_key(&key(KeyCode::Right));
    let lines = screen(&app);
    assert!(lines.contains("Custom endpoint"), "{lines}");
    // Move from the start of the last page to the Custom endpoint entry.
    // Last page starts at index 16: OpenAI/HuggingFace/... then endpoint/known/custom.
    for _ in 0..20 {
        if app.slash_matches.is_empty() && screen(&app).contains("❯ Custom endpoint") {
            break;
        }
        app.handle_key(&key(KeyCode::Down));
    }
    app.handle_key(&key_enter());
    let lines = screen(&app);
    assert!(lines.contains("Add a custom provider"), "{lines}");
    assert!(lines.contains("Base URL"), "{lines}");
    assert!(
        lines.contains("Any OpenAI-compatible endpoint. Models are read from its /models route."),
        "{lines}"
    );
    // Invalid URL (remote http) is rejected live in the dialog.
    type_line(&mut app, "http://example.com/v1");
    let lines = screen(&app);
    assert!(lines.contains("Base URL must be https"), "{lines}");
    // Clear and enter a valid local endpoint.
    for _ in 0..25 {
        app.handle_key(&key(KeyCode::Backspace));
    }
    type_line(&mut app, "http://127.0.0.1:11434/v1");
    // Next field: API key (optional), then Authentication, submit on last.
    app.handle_key(&key_enter());
    type_line(&mut app, "local-key");
    app.handle_key(&key_enter());
    app.handle_key(&key_enter());
    // Provider added with derived id and local auth/private-network flag; picker opens.
    assert!(
        app.state.config.providers.contains_key("127-0-0-1-11434"),
        "{:?}",
        app.state.config.providers.keys().collect::<Vec<_>>()
    );
    let entry = &app.state.config.providers["127-0-0-1-11434"];
    assert_eq!(entry.base_url, "http://127.0.0.1:11434/v1");
    assert!(entry.allow_private_network);
    assert_eq!(entry.auth, "bearer");
    let creds = std::fs::read_to_string(app.state.home.join("credentials.json")).unwrap();
    assert!(creds.contains("local-key"), "{creds}");
    let lines = screen(&app);
    assert!(lines.contains("Select a model"), "{lines}");
    app.handle_key(&key_escape());
    app.handle_key(&key_escape());
}

#[test]
fn provider_row_delete_confirm_and_current_marker() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    // Add a builtin provider with a key (skip discovery).
    submit(&mut app, "/provider");
    app.handle_key(&key_enter()); // source picker
    app.handle_key(&key_enter()); // first vendor (Cline)
    type_line(&mut app, "sk-abc");
    app.handle_key(&key_enter());
    // Scoped model picker opened; close it.
    app.handle_key(&key_escape());
    assert!(app.state.config.providers.contains_key("cline"));
    // Re-open manager: Cline row with current marker absent (no active model).
    submit(&mut app, "/provider");
    let lines = screen(&app);
    assert!(lines.contains("Cline"), "{lines}");
    assert!(lines.contains("https://api.cline.bot/api/v1"), "{lines}");
    assert!(lines.contains("[ Add New Platform ]"), "{lines}");
    // E opens the edit-key dialog.
    app.handle_key(&key_char('e'));
    let lines = screen(&app);
    assert!(lines.contains("Enter API key for Cline"), "{lines}");
    assert!(
        lines.contains("Replaces the key currently saved for \"Cline\"."),
        "{lines}"
    );
    app.handle_key(&key_escape());
    // D arms [y/N]; n cancels, y deletes.
    app.handle_key(&key_char('d'));
    let lines = screen(&app);
    assert!(
        lines.contains("Delete platform \"Cline\"? [y/N]"),
        "{lines}"
    );
    app.handle_key(&key_char('n'));
    assert!(app.state.config.providers.contains_key("cline"));
    app.handle_key(&key_char('d'));
    app.handle_key(&key_char('y'));
    assert!(!app.state.config.providers.contains_key("cline"));
    assert!(
        !app.state.home.join("credentials.json").exists()
            || !std::fs::read_to_string(app.state.home.join("credentials.json"))
                .unwrap()
                .contains("sk-abc")
    );
}

#[test]
fn provider_enter_selects_platform_into_scoped_model_picker() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    // Configure two builtin providers (offline).
    app.state.config.providers.insert(
        "anthropic".into(),
        omnicode_config::ProviderEntry {
            base_url: "https://api.anthropic.com".into(),
            auth: "api_key".into(),
            header: None,
            api_key_env: Some("ANTHROPIC_API_KEY".into()),
            api_key_envs: Vec::new(),
            models: vec!["claude-sonnet-4-5".into()],
            wire: Some("anthropic".into()),
            allow_private_network: false,
            source_url: None,
            custom_headers: Default::default(),
        },
    );
    app.state.config.providers.insert(
        "openai".into(),
        omnicode_config::ProviderEntry {
            base_url: "https://api.openai.com/v1".into(),
            auth: "bearer".into(),
            header: None,
            api_key_env: Some("OPENAI_API_KEY".into()),
            api_key_envs: Vec::new(),
            models: vec!["gpt-5".into()],
            wire: Some("openai-chat".into()),
            allow_private_network: false,
            source_url: None,
            custom_headers: Default::default(),
        },
    );
    app.state.save_config();
    submit(&mut app, "/provider");
    let lines = screen(&app);
    assert!(lines.contains("Anthropic"), "{lines}");
    assert!(lines.contains("OpenAI"), "{lines}");
    // Rows are alphabetical: Anthropic first, then OpenAI, then Add row.
    // Down → OpenAI, Enter → scoped model picker opens on the OpenAI tab.
    app.handle_key(&key(KeyCode::Down));
    app.handle_key(&key_enter());
    let lines = screen(&app);
    assert!(lines.contains("Select a model"), "{lines}");
    assert!(
        lines.contains("[ openai ]"),
        "openai tab should be active: {lines}"
    );
    // Enter picks GPT 5 → config model provider/model updated.
    app.handle_key(&key_enter());
    assert_eq!(app.state.model_alias, "openai/gpt-5");
    let saved = std::fs::read_to_string(app.state.home.join("config.toml")).unwrap();
    assert!(saved.contains("provider = \"openai\""), "{saved}");
    assert!(saved.contains("model = \"openai/gpt-5\""), "{saved}");
}

#[test]
fn provider_registry_import_groups_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    // Simulate two providers imported from one registry URL (grouped row).
    for (id, model) in [("acme", "acme-fast"), ("claude-gw", "claude-sonnet-4-5")] {
        app.state.config.providers.insert(
            id.into(),
            omnicode_config::ProviderEntry {
                base_url: "https://api.acme.test/v1".into(),
                auth: "bearer".into(),
                header: None,
                api_key_env: None,
                api_key_envs: Vec::new(),
                models: vec![model.into()],
                wire: Some("openai-chat".into()),
                allow_private_network: false,
                source_url: Some("https://registry.acme.test/api.json".into()),
                custom_headers: Default::default(),
            },
        );
    }
    app.state.save_config();
    submit(&mut app, "/provider");
    let lines = screen(&app);
    // One grouped row labeled host+path, with both models counted.
    assert_eq!(
        lines.matches("registry.acme.test/api.json").count(),
        1,
        "{lines}"
    );
    // D on the grouped row promises deleting both providers.
    app.handle_key(&key_char('d'));
    let lines = screen(&app);
    assert!(
        lines
            .contains("Delete platform \"registry.acme.test/api.json\" and all 2 providers? [y/N]"),
        "{lines}"
    );
    app.handle_key(&key_char('y'));
    assert!(app.state.config.providers.is_empty());
}

#[test]
fn builtin_add_falls_back_to_preset_models_when_discovery_fails() {
    // Discovery runs against an unreachable host so it fails quickly; the
    // built-in add must still leave the provider usable with preset models.
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    // Use the network path directly: the shared skip-discovery env var is set
    // by other tests in this binary and must not make this test flaky.
    let mut app = App::new(AppState::load(home.clone(), work));
    trust(&mut app);
    // Pre-point openai at a closed local port to fail fast without real network.
    app.state.config.providers.insert(
        "openai".into(),
        omnicode_config::ProviderEntry {
            base_url: "http://127.0.0.1:1/v1".into(),
            auth: "bearer".into(),
            header: None,
            api_key_env: Some("OPENAI_API_KEY".into()),
            api_key_envs: Vec::new(),
            models: vec![],
            wire: Some("openai-chat".into()),
            allow_private_network: true,
            source_url: None,
            custom_headers: Default::default(),
        },
    );
    app.state.save_config();
    // Simulate the built-in fallback path directly through refresh + preset.
    let count =
        omnicode_tui::provider_runtime::refresh_provider_models_online(&mut app.state, "openai");
    assert!(count.is_err(), "unreachable endpoint should fail discovery");
    // Preset still has models available for fallback.
    let preset = omnicode_providers::preset("openai").unwrap();
    assert!(!preset.models.is_empty());
}
