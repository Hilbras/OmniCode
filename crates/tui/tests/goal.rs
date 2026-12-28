//! Goal-mode TUI tests: `/goal` parser/dispatch, goal status box, footer
//! badge, lifecycle markers, goal start permission prompt, discovery/next.

use omnicode_sdk::tools::goal::GoalState;
use omnicode_tui::App;
use omnicode_tui::goal_cmd::{
    ParsedGoalCommand, goal_objective_length_warning, parse_goal_command,
};
use omnicode_tui::keys::{key_char, key_enter};
use omnicode_tui::state::AppState;

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let state = AppState::load(home, work);
    let mut app = App::new(state);
    app.handle_key(&key_enter());
    app
}

fn screen(app: &App) -> String {
    app.render_lines(100, 40)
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

fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&key_char(c));
    }
}

fn goal() -> GoalState {
    GoalState::new("g1", "Ship it")
}

#[test]
fn parser_matches_old_grammar() {
    assert_eq!(parse_goal_command(""), ParsedGoalCommand::Status);
    assert_eq!(parse_goal_command("status"), ParsedGoalCommand::Status);
    assert_eq!(parse_goal_command("pause"), ParsedGoalCommand::Pause);
    assert_eq!(parse_goal_command("resume"), ParsedGoalCommand::Resume);
    assert_eq!(parse_goal_command("cancel"), ParsedGoalCommand::Cancel);
    assert_eq!(
        parse_goal_command("clear"),
        ParsedGoalCommand::Create {
            objective: "clear".into(),
            replace: false
        }
    );
    assert_eq!(
        parse_goal_command("Ship feature X"),
        ParsedGoalCommand::Create {
            objective: "Ship feature X".into(),
            replace: false
        }
    );
    assert_eq!(
        parse_goal_command("--retry-strategy Ship feature X"),
        ParsedGoalCommand::Create {
            objective: "--retry-strategy Ship feature X".into(),
            replace: false
        }
    );
    assert_eq!(
        parse_goal_command("-- cancel"),
        ParsedGoalCommand::Create {
            objective: "cancel".into(),
            replace: false
        }
    );
    assert_eq!(
        parse_goal_command("replace Ship feature Y"),
        ParsedGoalCommand::Create {
            objective: "Ship feature Y".into(),
            replace: true
        }
    );
    assert_eq!(
        parse_goal_command("next Ship release notes"),
        ParsedGoalCommand::NextAdd {
            objective: "Ship release notes".into()
        }
    );
    assert_eq!(
        parse_goal_command("next manage"),
        ParsedGoalCommand::NextManage
    );
    let err = parse_goal_command("next");
    assert!(matches!(err, ParsedGoalCommand::Error { hint: true, .. }));
    let long = parse_goal_command(&"x".repeat(4001));
    assert!(matches!(
        long,
        ParsedGoalCommand::Error {
            restore_input: true,
            ..
        }
    ));
    assert!(goal_objective_length_warning(&format!("/goal {}", "x".repeat(4001))).is_some());
    assert!(goal_objective_length_warning("/goal Ship feature X").is_none());
    assert!(goal_objective_length_warning(&format!("/goalie {}", "x".repeat(4001))).is_none());
}

#[test]
fn goal_status_without_goal_and_with_goal_panel() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    type_line(&mut app, "/goal status");
    app.handle_key(&key_enter());
    assert!(
        screen(&app).contains("No goal set. Start one with `/goal <objective>`."),
        "{}",
        screen(&app)
    );
    // Seed a live goal and prove the status box renders.
    app.state.goal = Some(goal());
    type_line(&mut app, "/goal");
    app.handle_key(&key_enter());
    let s = screen(&app);
    assert!(s.contains("Goal · active"), "{s}");
    assert!(s.contains("▌ Ship it"), "{s}");
    assert!(s.contains("Running"), "{s}");
    assert!(s.contains("Turns"), "{s}");
    assert!(
        s.contains("No stop condition — runs until evaluated complete."),
        "{s}"
    );
}
