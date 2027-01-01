//! `tui.toml` preferences and custom themes (spec 0028b).

use std::fs;
use std::os::unix::fs::PermissionsExt;

use omnicode_tui::App;
use omnicode_tui::custom_theme;
use omnicode_tui::editor_launch::resolve_editor;
use omnicode_tui::keys::key_enter;
use omnicode_tui::state::AppState;
use omnicode_tui::theme::Palette;
use omnicode_tui::tui_prefs::{self, TuiPrefs};
use ratatui::style::Color;

fn app_in(home: &std::path::Path, work: &std::path::Path) -> App {
    fs::create_dir_all(home).unwrap();
    fs::create_dir_all(work).unwrap();
    let mut app = App::new(AppState::load(home.to_path_buf(), work.to_path_buf()));
    app.handle_key(&key_enter());
    assert!(app.state.trusted);
    app
}

fn last_text(app: &App) -> String {
    app.transcript
        .last()
        .map(|item| item.text.clone())
        .unwrap_or_default()
}

#[test]
fn tui_toml_loads_preferences_defaults_and_rejects_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    assert_eq!(tui_prefs::load(home).unwrap(), TuiPrefs::default());
    fs::write(
        home.join("tui.toml"),
        "theme = \"light\"\neditor = \"nano\"\nnotifications = false\nauto_update = false\n",
    )
    .unwrap();
    let prefs = tui_prefs::load(home).unwrap();
    assert_eq!(prefs.theme.as_deref(), Some("light"));
    assert_eq!(prefs.editor.as_deref(), Some("nano"));
    assert!(!prefs.notifications_enabled());
    assert!(!prefs.auto_update_enabled());
    assert!(TuiPrefs::default().notifications_enabled());
    assert!(TuiPrefs::default().auto_update_enabled());
    let saved_path = tui_prefs::path(home);
    tui_prefs::save(home, &prefs).unwrap();
    assert!(saved_path.exists());
    assert_eq!(tui_prefs::load(home).unwrap(), prefs);

    fs::write(home.join("tui.toml"), "bogus = true\n").unwrap();
    assert!(tui_prefs::load(home).is_err());
}

#[test]
fn startup_applies_theme_and_theme_command_persists_tui_toml() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::write(home.join("tui.toml"), "theme = \"light\"\n").unwrap();
    let mut app = App::new(AppState::load(home.clone(), work));
    app.handle_key(&key_enter());
    assert_eq!(app.state.theme, "light");
    assert_eq!(app.palette, Palette::light());

    app.dispatch_slash("/theme dark");
    assert_eq!(app.state.theme, "dark");
    assert_eq!(app.palette, Palette::dark());
    let prefs = tui_prefs::load(&home).unwrap();
    assert_eq!(prefs.theme.as_deref(), Some("dark"));

    app.dispatch_slash("/theme");
    assert_eq!(app.state.theme, "light");
    assert_eq!(
        tui_prefs::load(&home).unwrap().theme.as_deref(),
        Some("light")
    );

    app.dispatch_slash("/theme purple");
    assert!(last_text(&app).contains("Unknown theme: purple"));
    assert_eq!(app.state.theme, "light");
}

#[test]
fn custom_theme_template_parse_edit_reset_and_reload() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    let mut app = app_in(&home, &work);

    // Missing custom theme fails cleanly.
    app.dispatch_slash("/theme custom");
    assert!(last_text(&app).contains("No custom theme found"));
    assert_eq!(app.state.theme, "dark");

    // Creating the template selects and persists the custom theme.
    app.dispatch_slash("/custom-theme");
    let path = custom_theme::path(&home);
    assert!(path.exists());
    assert_eq!(app.state.theme, "custom");
    assert_eq!(app.palette.primary, Color::Rgb(0xF9, 0xD0, 0x6A));
    assert_eq!(
        tui_prefs::load(&home).unwrap().theme.as_deref(),
        Some("custom")
    );
    assert!(last_text(&app).contains("Custom theme loaded from"));

    // Partial custom file: specified tokens override, others keep dark.
    fs::write(&path, "primary = \"#112233\"\ntext = \"#445566\"\n").unwrap();
    app.dispatch_slash("/reload-tui");
    assert_eq!(app.state.theme, "custom");
    assert_eq!(app.palette.primary, Color::Rgb(0x11, 0x22, 0x33));
    assert_eq!(app.palette.text, Color::Rgb(0x44, 0x55, 0x66));
    assert_eq!(app.palette.success, Palette::dark().success);
    assert!(last_text(&app).contains("Reloaded TUI preferences (theme: custom)."));

    // Invalid color fails without replacing the palette.
    fs::write(&path, "primary = \"nope\"\n").unwrap();
    app.dispatch_slash("/reload-tui");
    assert!(last_text(&app).contains("primary: invalid color"));
    assert_eq!(app.palette.primary, Color::Rgb(0x11, 0x22, 0x33));

    // `/custom-theme edit` runs the configured editor and reloads the file.
    let script = dir.path().join("theme.sh");
    fs::write(
        &script,
        "#!/bin/sh\nprintf 'primary = \"#abcdef\"\\n' > \"$OMNICODE_EDITOR_FILE\"\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        home.join("tui.toml"),
        format!("theme = \"custom\"\neditor = \"{}\"\n", script.display()),
    )
    .unwrap();
    app.dispatch_slash("/custom-theme edit");
    assert_eq!(app.palette.primary, Color::Rgb(0xAB, 0xCD, 0xEF));
    assert!(fs::read_to_string(&path).unwrap().contains("#abcdef"));
    assert!(last_text(&app).contains("Custom theme updated at"));

    // Reset restores the starter template.
    app.dispatch_slash("/custom-theme reset");
    assert_eq!(app.palette.primary, Color::Rgb(0xF9, 0xD0, 0x6A));
    assert!(fs::read_to_string(&path).unwrap().contains("#f9d06a"));
    assert!(last_text(&app).contains("Custom theme reset at"));
}

#[test]
fn custom_theme_parser_and_editor_resolution_priority() {
    let palette =
        custom_theme::parse("primary = \"#abc\"\naccent = \"#010203\"\nwarning = \"#fff\"\n")
            .unwrap();
    assert_eq!(palette.primary, Color::Rgb(0xAA, 0xBB, 0xCC));
    assert_eq!(palette.accent, Color::Rgb(1, 2, 3));
    assert_eq!(palette.warning, Color::Rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(palette.role_user, Palette::dark().role_user);
    assert!(custom_theme::parse("primary = \"#12\"\n").is_err());
    assert!(custom_theme::parse("unknown = \"#000000\"\n").is_err());
    assert!(custom_theme::parse_color("#12345").is_err());

    let prefs = TuiPrefs {
        editor: Some("nano --wait".into()),
        ..Default::default()
    };
    assert_eq!(resolve_editor(&prefs, None).as_deref(), Some("nano --wait"));
    assert_eq!(resolve_editor(&prefs, Some("vim")).as_deref(), Some("vim"));
    assert_eq!(
        resolve_editor(
            &TuiPrefs {
                editor: Some("  ".into()),
                ..Default::default()
            },
            Some(" ")
        )
        .is_none(),
        resolve_editor(&TuiPrefs::default(), None).is_none()
    );
}
