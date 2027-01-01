//! New TUI slash commands (spec 0028a): command table/aliases, settings and
//! experiments pages, secondary-model/reload commands, editor command,
//! connectors, feedback, web, stubs, init/export/copy.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use omnicode_tui::App;
use omnicode_tui::commands::{COMMANDS, find};
use omnicode_tui::keys::{key_char, key_down, key_enter, key_escape, key_tab};
use omnicode_tui::pages::Page;
use omnicode_tui::state::AppState;
use serde_json::json;

fn render(app: &App) -> String {
    app.render_lines(120, 40)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect()
}

fn last_text(app: &App) -> String {
    app.transcript
        .last()
        .map(|item| item.text.clone())
        .unwrap_or_default()
}

fn base_config() -> &'static str {
    "[model]\nprovider = \"anthropic\"\nmodel = \"anthropic/alpha\"\neffort = \"high\"\n\n[permissions]\nmode = \"auto\"\n"
}

#[test]
fn command_table_lists_all_commands_and_aliases() {
    assert_eq!(COMMANDS.len(), 56);
    let mut seen = std::collections::BTreeSet::new();
    for cmd in COMMANDS {
        assert!(seen.insert(cmd.name), "duplicate command name {}", cmd.name);
        assert!(
            !cmd.description.is_empty(),
            "{} has no description",
            cmd.name
        );
        for alias in cmd.aliases {
            assert!(
                seen.insert(*alias),
                "duplicate command/alias {alias} on {}",
                cmd.name
            );
        }
    }
    for (alias, target) in [
        ("task", "tasks"),
        ("config", "settings"),
        ("experimental", "experiments"),
        ("subagent-model", "secondary-model"),
        ("export", "export-md"),
        ("rc", "remote-control"),
        ("install-desktop", "desktop"),
        ("bug", "feedback"),
        ("disconnect", "logout"),
        ("thinking", "effort"),
    ] {
        let cmd = find(alias).unwrap_or_else(|| panic!("alias {alias} missing"));
        assert_eq!(cmd.name, target, "alias {alias}");
    }
    for builtin in [
        "mcp-config",
        "custom-theme",
        "update-config",
        "check-omnicode-docs",
        "import-from-cc-codex",
        "sub-skill",
    ] {
        assert!(find(builtin).is_some(), "built-in skill {builtin} missing");
    }
    assert!(omnicode_tui::builtin_skills::is_sub_skill_dotted(
        "sub-skill.review"
    ));
    assert!(omnicode_tui::builtin_skills::is_sub_skill_dotted(
        "sub-skill.consolidate"
    ));
    assert!(!omnicode_tui::builtin_skills::is_sub_skill_dotted(
        "sub-skill.other"
    ));
    let variant = omnicode_tui::builtin_skills::resolve("sub-skill.review").unwrap();
    assert_eq!(variant.name, "sub-skill.review");
    assert_eq!(variant.source, omnicode_sdk::skills::SkillSource::Builtin);
}

#[test]
fn settings_and_experiments_pages_render_and_toggle() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::write(home.join("config.toml"), base_config()).unwrap();
    let mut app = App::new(AppState::load(home.clone(), work));
    app.handle_key(&key_enter());

    app.dispatch_slash("/settings");
    assert!(matches!(app.page, Some(Page::Settings(_))));
    let text = render(&app);
    assert!(text.contains("Settings"), "{text}");
    assert!(text.contains("[Config]"), "{text}");
    assert!(text.contains("Preferences"), "{text}");
    assert!(text.contains("anthropic/alpha"), "{text}");
    assert!(text.contains("Secondary model"), "{text}");
    app.handle_key(&key_tab());
    let prefs = render(&app);
    assert!(prefs.contains("[Preferences]"), "{prefs}");
    assert!(prefs.contains("tui.toml"), "{prefs}");
    fs::write(
        home.join("tui.toml"),
        "theme = \"light\"\neditor = \"nano --wait\"\n",
    )
    .unwrap();
    app.handle_key(&key_char('r'));
    let reloaded = render(&app);
    assert!(reloaded.contains("light"), "{reloaded}");
    assert!(reloaded.contains("nano --wait"), "{reloaded}");
    app.handle_key(&key_escape());
    assert!(app.page.is_none());

    // Experiments: memory defaults on, file restore defaults off.
    app.dispatch_slash("/experiments");
    assert!(matches!(app.page, Some(Page::Experiments(_))));
    let text = render(&app);
    assert!(text.contains("Experiments"), "{text}");
    assert!(text.contains("[on ] Memory"), "{text}");
    assert!(text.contains("[off] File restore"), "{text}");
    app.handle_key(&key_enter());
    let text = render(&app);
    assert!(text.contains("[off] Memory"), "{text}");
    assert!(text.contains("Memory disabled"), "{text}");
    let saved = omnicode_config::read_file(&home.join("config.toml"))
        .unwrap()
        .unwrap();
    assert_eq!(saved.experimental.memory, Some(false));
    app.handle_key(&key_down());
    app.handle_key(&key_char(' '));
    let saved = omnicode_config::read_file(&home.join("config.toml"))
        .unwrap()
        .unwrap();
    assert_eq!(saved.experimental.file_restore, Some(true));
    assert!(render(&app).contains("[on ] File restore"));
    app.handle_key(&key_escape());
    assert!(app.page.is_none());
}

#[test]
fn secondary_model_and_reload_commands() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::write(
        home.join("config.toml"),
        format!(
            "{}\n[secondary_model]\ndefault_model = \"fast\"\n\n[secondary_model.models.fast]\nprovider = \"anthropic\"\nmodel = \"haiku\"\neffort = \"low\"\n\n[secondary_model.models.deep]\nprovider = \"openai\"\nmodel = \"gpt\"\n",
            base_config()
        ),
    )
    .unwrap();
    let mut app = App::new(AppState::load(home.clone(), work));
    app.handle_key(&key_enter());

    app.dispatch_slash("/secondary-model");
    let text = last_text(&app);
    assert!(text.contains("Secondary model: fast"), "{text}");
    assert!(text.contains("Available: deep, fast"), "{text}");
    app.dispatch_slash("/subagent-model list");
    let list = last_text(&app);
    assert!(
        list.contains("fast: anthropic/haiku (effort low)"),
        "{list}"
    );
    assert!(list.contains("deep: openai/gpt"), "{list}");
    app.dispatch_slash("/secondary-model deep");
    let saved = omnicode_config::read_file(&home.join("config.toml"))
        .unwrap()
        .unwrap();
    assert_eq!(saved.secondary_model.default_model.as_deref(), Some("deep"));
    app.dispatch_slash("/secondary-model wat");
    assert!(last_text(&app).contains("Unknown secondary model: wat"));
    app.dispatch_slash("/secondary-model clear");
    let saved = omnicode_config::read_file(&home.join("config.toml"))
        .unwrap()
        .unwrap();
    assert_eq!(saved.secondary_model.default_model, None);

    // /reload picks up external config edits.
    fs::write(
        home.join("config.toml"),
        "[model]\nprovider = \"openai\"\nmodel = \"openai/gpt\"\neffort = \"low\"\n\n[permissions]\nmode = \"yolo\"\n",
    )
    .unwrap();
    app.dispatch_slash("/reload");
    assert_eq!(app.state.model_alias, "openai/gpt");
    assert_eq!(
        app.state.permission_mode,
        omnicode_config::PermissionMode::Yolo
    );
    assert!(last_text(&app).contains("Reloaded configuration."));

    fs::write(home.join("tui.toml"), "theme = \"light\"\n").unwrap();
    app.dispatch_slash("/reload-tui");
    assert_eq!(app.state.theme, "light");
    assert!(last_text(&app).contains("Reloaded TUI preferences (theme: light)."));
}

#[test]
fn editor_command_and_page_run_external_editor() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::write(home.join("config.toml"), base_config()).unwrap();
    let script = dir.path().join("edit.sh");
    fs::write(
        &script,
        "#!/bin/sh\nprintf ' EDITED' >> \"$OMNICODE_EDITOR_FILE\"\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let script_str = script.display().to_string();

    let mut app = App::new(AppState::load(home.clone(), work.clone()));
    app.handle_key(&key_enter());
    app.draft = "draft text".into();
    app.dispatch_slash(&format!("/editor {script_str}"));
    assert_eq!(app.draft, "draft text EDITED");
    assert_eq!(app.cursor, app.draft.len());
    assert!(last_text(&app).contains("Edited input in"));

    // `/editor` without args opens the Editor page; Enter runs it.
    fs::write(
        home.join("tui.toml"),
        format!("editor = \"{}\"\n", script_str.replace('\\', "\\\\")),
    )
    .unwrap();
    app.draft.clear();
    app.cursor = 0;
    app.dispatch_slash("/editor");
    assert!(matches!(app.page, Some(Page::Editor(_))));
    let text = render(&app);
    assert!(text.contains("External Editor"), "{text}");
    assert!(text.contains(&script_str), "{text}");
    app.handle_key(&key_enter());
    assert!(app.page.is_none());
    assert_eq!(app.draft, " EDITED");
    assert!(last_text(&app).contains("Updated input from editor."));
}

#[test]
fn connectors_feedback_web_and_planning_stubs() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::write(
        home.join("config.toml"),
        format!(
            "{}[providers.local]\nbase_url = \"http://127.0.0.1:9\"\nauth = \"bearer\"\nmodels = [\"m\"]\n",
            base_config()
        ),
    )
    .unwrap();
    fs::write(
        home.join("mcp.json"),
        r#"{"mcpServers":{"demo":{"command":"echo","args":["hi"]}}}"#,
    )
    .unwrap();
    let mut app = App::new(AppState::load(home.clone(), work));
    app.handle_key(&key_enter());

    app.dispatch_slash("/connectors");
    assert!(matches!(app.page, Some(Page::Connectors(_))));
    let text = render(&app);
    assert!(text.contains("Connectors"), "{text}");
    assert!(text.contains("managed:omnicode"), "{text}");
    assert!(text.contains("not signed in"), "{text}");
    assert!(text.contains("missing key"), "{text}");
    assert!(text.contains("demo"), "{text}");
    app.handle_key(&key_escape());
    assert!(app.page.is_none());

    app.dispatch_slash("/feedback");
    assert!(last_text(&app).contains("https://github.com/Hilbras/OmniCode/issues"));
    app.dispatch_slash("/bug something broke");
    let feedback_dir = home.join("feedback");
    let files: Vec<_> = fs::read_dir(&feedback_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1);
    let body = fs::read_to_string(&files[0]).unwrap();
    assert!(body.contains("something broke"), "{body}");
    assert!(body.contains("Session: none"), "{body}");
    assert!(last_text(&app).contains("Saved feedback draft"));

    app.dispatch_slash("/web --no-open");
    assert!(last_text(&app).contains("The web daemon is not running."));
    fs::write(
        home.join("daemon.pid"),
        json!({"pid": 77, "http": "http://127.0.0.1:4242", "started_at_ms": 1}).to_string(),
    )
    .unwrap();
    fs::write(home.join("daemon.token"), "tok").unwrap();
    app.dispatch_slash("/web --no-open");
    assert!(last_text(&app).contains("Web UI: http://127.0.0.1:4242/#token=tok"));

    app.dispatch_slash("/remote-control");
    let text = last_text(&app);
    assert!(text.contains("not available in this build yet"), "{text}");
    assert!(text.contains("W4-12"), "{text}");
    app.dispatch_slash("/rc");
    assert!(last_text(&app).contains("W4-12"));
    app.dispatch_slash("/desktop");
    assert!(last_text(&app).contains("W4-01"));
    app.dispatch_slash("/install-desktop");
    assert!(last_text(&app).contains("W4-01"));
}
