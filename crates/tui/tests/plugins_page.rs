//! `/plugins` TUI tests (spec 0024c): parser, page actions, plugin slash
//! commands in completion, and end-to-end install/disable/remove through the
//! SDK from a temp home.

use std::fs;

use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_enter, key_escape};
use omnicode_tui::pages::Page;
use omnicode_tui::pages::plugins_cmd::{ParsedPluginsCommand, parse_plugins_command};
use omnicode_tui::state::AppState;

fn render(app: &mut App) -> String {
    app.render_lines(140, 40)
        .iter()
        .map(|line| {
            let mut text = String::new();
            for span in &line.spans {
                text.push_str(&span.content);
            }
            text.push('\n');
            text
        })
        .collect()
}

fn write_plugin(root: &std::path::Path, name: &str) {
    fs::create_dir_all(root.join("skills/using-demo")).unwrap();
    fs::write(
        root.join("skills/using-demo/SKILL.md"),
        "---\nname: using-demo\ndescription: Demo workflow\n---\n\n# Demo\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("commands")).unwrap();
    fs::write(
        root.join("commands/report.md"),
        "---\ndescription: Make a report\n---\n\nReport on $ARGUMENTS.\n",
    )
    .unwrap();
    fs::write(
        root.join("omnicode.plugin.json"),
        serde_json::json!({
            "name": name,
            "version": "1.0.0",
            "permissions": ["commands"],
            "skills": "./skills",
            "commands": "./commands",
            "instructions": ["Plugin instruction."]
        })
        .to_string(),
    )
    .unwrap();
}

#[test]
fn parse_plugins_command_matches_copy() {
    assert_eq!(parse_plugins_command(""), ParsedPluginsCommand::Open);
    assert_eq!(parse_plugins_command("list"), ParsedPluginsCommand::List);
    assert_eq!(
        parse_plugins_command("install ./my-plugin"),
        ParsedPluginsCommand::Install("./my-plugin".into())
    );
    assert_eq!(
        parse_plugins_command("info demo"),
        ParsedPluginsCommand::Info("demo".into())
    );
    assert_eq!(
        parse_plugins_command("enable demo"),
        ParsedPluginsCommand::Enable("demo".into())
    );
    assert_eq!(
        parse_plugins_command("disable demo"),
        ParsedPluginsCommand::Disable("demo".into())
    );
    assert_eq!(
        parse_plugins_command("remove demo"),
        ParsedPluginsCommand::Remove("demo".into())
    );
    assert_eq!(
        parse_plugins_command("reload"),
        ParsedPluginsCommand::Reload
    );
    assert_eq!(
        parse_plugins_command("install"),
        ParsedPluginsCommand::Error("Usage: /plugins install <path>".into())
    );
    assert!(matches!(
        parse_plugins_command("wat"),
        ParsedPluginsCommand::Error(message) if message.starts_with("Unknown subcommand \"wat\".")
    ));
    let cmd = omnicode_tui::commands::find("plugins").expect("plugins slash command");
    assert!(cmd.argument_hint.contains("install"));
    let args: Vec<&str> = omnicode_tui::arg_completion::complete("plugins", "")
        .into_iter()
        .map(|arg| arg.value)
        .collect();
    assert_eq!(
        args,
        vec![
            "list", "install", "info", "enable", "disable", "remove", "reload"
        ]
    );
}

#[test]
fn plugins_page_lists_toggles_removes_and_slash_dispatches() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let src = dir.path().join("src-plugin");
    write_plugin(&src, "demo-plugin");
    omnicode_sdk::plugins::install_local(&home, &src, "0.1.0").unwrap();

    let mut app = App::new(AppState::load(home.clone(), work.clone()));
    app.state.session_id = Some("s-1".into());
    app.handle_key(&key_enter()); // trust

    // `/plugins` opens the page; list shows the plugin.
    app.dispatch_slash("/plugins");
    assert!(matches!(app.page, Some(Page::Plugins(_))));
    let lines = render(&mut app);
    assert!(lines.contains("Installed Plugins (1)"), "{lines}");
    assert!(lines.contains("demo-plugin"), "{lines}");
    assert!(lines.contains("[enabled]"), "{lines}");

    // Space toggles enabled -> disabled.
    app.handle_key(&key_char(' '));
    let disabled = render(&mut app);
    assert!(disabled.contains("[disabled]"), "{disabled}");
    assert!(
        disabled.contains("Plugin demo-plugin disabled"),
        "{disabled}"
    );

    // Space toggles back on; d then y removes.
    app.handle_key(&key_char(' '));
    app.handle_key(&key_char('d'));
    assert!(render(&mut app).contains("Remove plugin demo-plugin? (y/n)"));
    app.handle_key(&key_char('y'));
    let removed = render(&mut app);
    assert!(removed.contains("Installed Plugins (0)"), "{removed}");
    assert!(removed.contains("No plugins installed."), "{removed}");
    app.handle_key(&key_escape());
    assert!(app.page.is_none());

    // Slash flows: install, list, info, disable, enable, remove, reload.
    let src_str = src.display().to_string();
    app.dispatch_slash(&format!("/plugins install {src_str}"));
    let installed = render(&mut app);
    assert!(
        installed.contains("Installed plugin demo-plugin 1.0.0"),
        "{installed}"
    );

    app.dispatch_slash("/plugins list");
    let listed = render(&mut app);
    assert!(
        listed.contains("demo-plugin  v1.0.0  [enabled]"),
        "{listed}"
    );

    app.dispatch_slash("/plugins info demo-plugin");
    let info = render(&mut app);
    assert!(info.contains("Plugin demo-plugin"), "{info}");
    assert!(info.contains("commands: demo-plugin:report"), "{info}");
    assert!(info.contains("skills: 1"), "{info}");

    // Plugin command appears in completion and dispatches its rendered prompt.
    app.draft.clear();
    app.cursor = 0;
    app.dispatch_slash("/plug");
    let popup = render(&mut app);
    assert!(popup.contains("plugins"), "{popup}");
    app.draft.clear();
    app.cursor = 0;
    app.dispatch_slash("/demo-plugin:report TSLA");
    let transcript = app
        .transcript
        .iter()
        .map(|item| item.text.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(transcript.contains("Report on TSLA."), "{transcript}");

    app.dispatch_slash("/plugins disable demo-plugin");
    assert!(render(&mut app).contains("Plugin demo-plugin disabled."));
    app.dispatch_slash("/plugins enable demo-plugin");
    assert!(render(&mut app).contains("Plugin demo-plugin enabled."));
    app.dispatch_slash("/plugins reload");
    assert!(render(&mut app).contains("Plugins reloaded."));
    app.dispatch_slash("/plugins remove demo-plugin");
    assert!(render(&mut app).contains("Removed plugin demo-plugin."));
    app.dispatch_slash("/plugins info demo-plugin");
    assert!(render(&mut app).contains("Plugin demo-plugin is not installed."));
}

#[test]
fn plugins_page_update_reinstalls_from_source() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let src = dir.path().join("src-plugin");
    write_plugin(&src, "demo-plugin");
    omnicode_sdk::plugins::install_local(&home, &src, "0.1.0").unwrap();

    // Bump the source manifest version.
    let manifest_path = src.join("omnicode.plugin.json");
    let mut manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
    manifest["version"] = serde_json::json!("1.1.0");
    fs::write(&manifest_path, manifest.to_string()).unwrap();

    let mut app = App::new(AppState::load(home.clone(), work.clone()));
    app.state.session_id = Some("s-1".into());
    app.handle_key(&key_enter());
    app.dispatch_slash("/plugins");
    app.handle_key(&key_char('u'));
    let lines = render(&mut app);
    assert!(
        lines.contains("Updated plugin demo-plugin to 1.1.0"),
        "{lines}"
    );
    assert!(lines.contains("v1.1.0"), "{lines}");
}
