//! Built-in skill commands and dynamic `/skill:<name>`, shorthand and dotted
//! dispatch (spec 0028a).

use std::fs;

use omnicode_sdk::{MAIN_AGENT, SessionStore};
use omnicode_tui::keys::{key_char, key_enter, key_tab};
use omnicode_tui::state::AppState;
use omnicode_tui::{App, TranscriptKind};

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter());
    assert!(app.state.trusted);
    app
}

fn write_skill(root: &std::path::Path, dir_name: &str, name: &str, description: &str, body: &str) {
    let dir = root.join(dir_name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n---\n{body}\n"),
    )
    .unwrap();
}

fn render(app: &App) -> String {
    app.render_lines(110, 40)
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

fn skill_cards(app: &App) -> Vec<(String, Option<String>)> {
    app.transcript
        .iter()
        .filter_map(|item| match &item.kind {
            TranscriptKind::SkillActivated { name, args } => Some((name.clone(), args.clone())),
            _ => None,
        })
        .collect()
}

fn events(app: &App) -> Vec<(String, serde_json::Value)> {
    let id = app.state.session_id.clone().expect("session id");
    let store = SessionStore::open(&app.state.home).unwrap();
    store
        .records(&id, MAIN_AGENT)
        .unwrap()
        .into_iter()
        .map(|event| (event.kind, event.payload))
        .collect()
}

#[test]
fn explicit_skill_command_activates_records_and_hides_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    write_skill(
        &app.state.work_dir.join(".omnicode/skills"),
        "demo",
        "demo",
        "Demo skill",
        "Do the demo thing.",
    );
    app.dispatch_slash("/skill:demo hello world");
    assert_eq!(
        skill_cards(&app),
        vec![("demo".to_string(), Some("hello world".to_string()))]
    );
    let screen = render(&app);
    assert!(screen.contains("▶ Activated skill: demo"), "{screen}");
    assert!(screen.contains("hello world"), "{screen}");

    let records = events(&app);
    let activated = records
        .iter()
        .find(|(kind, _)| kind == "skill_activated")
        .expect("skill_activated event");
    assert_eq!(activated.1["skill_name"], "demo");
    assert_eq!(activated.1["trigger"], "user-slash");
    assert_eq!(activated.1["skill_args"], "hello world");
    assert_eq!(activated.1["source"], "project");
    assert_eq!(activated.1["trust"], "untrusted");
    let submitted = records
        .iter()
        .find(|(kind, _)| kind == "prompt_submitted")
        .expect("prompt_submitted event");
    assert_eq!(submitted.1["hidden"], true);
    assert!(
        submitted.1["text"]
            .as_str()
            .unwrap()
            .contains("<skill-content name=\"demo\""),
        "{:?}",
        submitted.1
    );
}

#[test]
fn shorthand_and_dotted_skill_resolution() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    let root = app.state.work_dir.join(".omnicode/skills");
    write_skill(&root, "alpha", "alpha", "Alpha skill", "Alpha body.");
    write_skill(
        &root,
        "alpha.beta",
        "alpha.beta",
        "Exact dotted skill",
        "Exact body.",
    );

    // Shorthand: unknown command name resolves to the skill.
    app.dispatch_slash("/alpha fast run");
    assert_eq!(
        skill_cards(&app).last(),
        Some(&("alpha".to_string(), Some("fast run".to_string())))
    );

    // Exact dotted skill name wins over parent fallback.
    app.dispatch_slash("/alpha.beta exact");
    assert_eq!(
        skill_cards(&app).last(),
        Some(&("alpha.beta".to_string(), Some("exact".to_string())))
    );
    app.dispatch_slash("/skill:alpha.beta explicit");
    assert_eq!(
        skill_cards(&app).last(),
        Some(&("alpha.beta".to_string(), Some("explicit".to_string())))
    );

    // Parent.sub fallback: sub becomes the first argument of the parent skill.
    let dir2 = tempfile::tempdir().unwrap();
    let mut app2 = app_in(dir2.path());
    write_skill(
        &app2.state.work_dir.join(".omnicode/skills"),
        "alpha",
        "alpha",
        "Alpha skill",
        "Alpha body.",
    );
    app2.dispatch_slash("/alpha.beta extra");
    assert_eq!(
        skill_cards(&app2),
        vec![("alpha".to_string(), Some("beta extra".to_string()))]
    );
}

#[test]
fn builtin_skill_commands_and_variants() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.dispatch_slash("/mcp-config");
    assert_eq!(
        skill_cards(&app).last(),
        Some(&("mcp-config".to_string(), None))
    );
    let records = events(&app);
    let activated = records
        .iter()
        .find(|(kind, _)| kind == "skill_activated")
        .expect("skill_activated event");
    assert_eq!(activated.1["skill_name"], "mcp-config");
    assert_eq!(activated.1["source"], "builtin");
    assert_eq!(activated.1["trust"], "trusted");
    assert_eq!(activated.1["skill_path"], "builtin/mcp-config.md");

    app.dispatch_slash("/sub-skill.review check this");
    assert_eq!(
        skill_cards(&app).last(),
        Some(&(
            "sub-skill.review".to_string(),
            Some("check this".to_string())
        ))
    );
    app.dispatch_slash("/sub-skill consolidate");
    assert_eq!(
        skill_cards(&app).last(),
        Some(&("sub-skill.consolidate".to_string(), None))
    );
    app.dispatch_slash("/skill:custom-theme");
    assert_eq!(
        skill_cards(&app).last(),
        Some(&("custom-theme".to_string(), None))
    );
    assert!(
        render(&app).contains("▶ Activated skill: custom-theme"),
        "{}",
        render(&app)
    );

    // Built-ins and variants appear in the skills catalog page.
    app.dispatch_slash("/skills");
    let screen = render(&app);
    assert!(screen.contains("mcp-config"), "{screen}");
    assert!(screen.contains("sub-skill.review"), "{screen}");

    // Unknown explicit skill and unknown shorthand errors.
    app.dispatch_slash("/skill:nope");
    assert!(
        app.transcript
            .last()
            .unwrap()
            .text
            .contains("Unknown skill: nope")
    );
    app.dispatch_slash("/definitely-not-a-skill");
    assert!(
        app.transcript
            .last()
            .unwrap()
            .text
            .contains("Unknown command: /definitely-not-a-skill")
    );
}

#[test]
fn dynamic_skill_completions_and_busy_queue() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    write_skill(
        &app.state.work_dir.join(".omnicode/skills"),
        "demo",
        "demo",
        "Demo skill",
        "Demo body.",
    );
    for c in "/skill:de".chars() {
        app.handle_key(&key_char(c));
    }
    assert!(
        app.slash_matches
            .iter()
            .any(|row| row.label() == "skill:demo"),
        "{:?}",
        app.slash_matches
            .iter()
            .map(|row| row.label())
            .collect::<Vec<_>>()
    );
    app.handle_key(&key_tab());
    assert_eq!(app.draft, "/skill:demo ");
    app.handle_key(&key_enter());

    // Busy: the activation prompt is queued hidden and steerable.
    let type_command = |app: &mut App, text: &str| {
        for c in text.chars() {
            app.handle_key(&key_char(c));
        }
        app.handle_key(&key_enter());
    };
    type_command(&mut app, "!sleep 2");
    assert!(app.active_shell.is_some());
    app.dispatch_slash("/skill:demo queued");
    assert_eq!(app.queued_messages.len(), 1);
    assert!(app.queued_messages[0].hidden);
    assert!(app.queued_messages[0].steerable());
    assert!(
        app.queued_messages[0]
            .text
            .contains("<skill-content name=\"demo\"")
    );
    assert_eq!(
        skill_cards(&app).last(),
        Some(&("demo".to_string(), Some("queued".to_string())))
    );
}
