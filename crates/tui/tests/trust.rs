//! Folder trust persistence + disclosure tests.

use omnicode_tui::App;
use omnicode_tui::keys::key_enter;
use omnicode_tui::state::AppState;

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    App::new(AppState::load(home, work))
}

fn trust(app: &mut App) {
    assert!(app.page.is_some(), "trust gate expected on first run");
    app.handle_key(&key_enter());
    assert!(app.state.trusted, "Enter trusts the folder");
    assert!(app.page.is_none(), "trust gate closes");
}

#[test]
fn trust_is_remembered_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    // A fresh App on the same home + work dir skips the trust gate.
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    let app2 = App::new(AppState::load(home, work));
    assert!(app2.state.trusted);
    assert!(app2.page.is_none(), "remembered trust skips the gate");
}

#[test]
fn trust_disclosure_lists_project_skill_root() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    let skill = work.join(".omnicode/skills/demo");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: demo\ndescription: d\n---\nbody\n",
    )
    .unwrap();
    let app = App::new(AppState::load(home, work.clone()));
    let screen: String = app
        .render_lines(100, 30)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(screen.contains("This folder activates:"), "{screen}");
    assert!(
        screen.contains(&format!(
            "Project skills: {}",
            work.join(".omnicode/skills").display()
        )),
        "{screen}"
    );
    // Without project skills the old copy stays.
    let dir2 = tempfile::tempdir().unwrap();
    let app2 = app_in(dir2.path());
    let screen2: String = app2
        .render_lines(100, 30)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(
        screen2.contains("No project integrations or instructions to activate."),
        "{screen2}"
    );
}
