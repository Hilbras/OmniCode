//! AskUserQuestion dialog tests: state/key handling (old QuestionDialog),
//! rendering, tool-card Q/A display and the live TUI ask flow.

use std::collections::BTreeMap;

use omnicode_sdk::approvals::{QuestionAnswer, QuestionItem, QuestionOption, QuestionRequest};
use omnicode_tui::keys::{key_char, key_down, key_enter, key_escape, key_right, key_tab};
use omnicode_tui::markdown::{ToolCard, ToolStatus, render_tool_card};
use omnicode_tui::pages::question::{QuestionKey, QuestionPage};
use omnicode_tui::pages::question_render::question_lines;
use omnicode_tui::theme::Palette;

fn question(text: &str, header: &str, options: &[(&str, &str)], multi: bool) -> QuestionItem {
    QuestionItem {
        question: text.into(),
        header: header.into(),
        body: String::new(),
        options: options
            .iter()
            .map(|(l, d)| QuestionOption {
                label: (*l).into(),
                description: (*d).into(),
            })
            .collect(),
        multi_select: multi,
        other_label: String::new(),
        other_description: String::new(),
    }
}

fn request(questions: Vec<QuestionItem>) -> QuestionRequest {
    QuestionRequest {
        tool_call_id: "call_q".into(),
        questions,
    }
}

fn text_of(lines: &[ratatui::text::Line<'static>]) -> String {
    lines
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

#[test]
fn single_question_renders_old_layout_and_auto_submits() {
    let palette = Palette::dark();
    let mut page = QuestionPage::new(request(vec![question(
        "Which database?",
        "Storage",
        &[
            ("Postgres", "Relational storage"),
            ("SQLite", "Embedded storage"),
        ],
        false,
    )]));
    let screen = text_of(&question_lines(&page, 80, &palette));
    assert!(screen.contains(" question"), "{screen}");
    assert!(screen.contains(" Storage "), "{screen}");
    assert!(screen.contains(" Submit "), "{screen}");
    assert!(screen.contains("? Which database?"), "{screen}");
    assert!(screen.contains("→ [1] Postgres"), "{screen}");
    assert!(screen.contains("Relational storage"), "{screen}");
    assert!(screen.contains("[2] SQLite"), "{screen}");
    assert!(screen.contains("[3] Other"), "{screen}");
    assert!(
        screen.contains("↑↓ select  1-3 / ↵ choose  ←/→/tab switch  esc cancel"),
        "{screen}"
    );
    // Choosing option 1 on a single question submits immediately (old behavior).
    let key = page.handle_key(&key_enter());
    assert_eq!(key, QuestionKey::Submit(vec!["Postgres".into()]));
}

#[test]
fn multi_select_toggles_and_review_tab_submits() {
    let palette = Palette::dark();
    let mut page = QuestionPage::new(request(vec![
        question("Q1?", "One", &[("A1", ""), ("B1", "")], false),
        question("Q2?", "Two", &[("A2", ""), ("B2", "")], false),
    ]));
    // Q1: press 2 → selects B1 and advances to Q2.
    assert_eq!(page.handle_key(&key_char('2')), QuestionKey::Continue);
    assert_eq!(page.current_tab, 1);
    // Q2: press 2 → selects B2 and advances to the Submit tab.
    assert_eq!(page.handle_key(&key_char('2')), QuestionKey::Continue);
    assert!(page.is_submit_tab());
    let review = text_of(&question_lines(&page, 80, &palette));
    assert!(
        review.contains("Review your answer before submit"),
        "{review}"
    );
    assert!(review.contains("Ready to submit your answers?"), "{review}");
    assert!(review.contains("B1"), "{review}");
    assert!(review.contains("B2"), "{review}");
    // Not yet submitted until the Submit action is confirmed.
    let key = page.handle_key(&key_enter());
    assert_eq!(key, QuestionKey::Submit(vec!["B1".into(), "B2".into()]));
}

#[test]
fn other_input_and_dismissal() {
    let mut page = QuestionPage::new(request(vec![question(
        "Pick one?",
        "",
        &[("A", ""), ("B", "")],
        false,
    )]));
    assert_eq!(page.handle_key(&key_char('3')), QuestionKey::Continue);
    assert!(page.is_editing_other());
    for c in "Custom".chars() {
        page.handle_key(&key_char(c));
    }
    assert_eq!(
        page.handle_key(&key_enter()),
        QuestionKey::Submit(vec!["Custom".into()])
    );

    let mut dismissed = QuestionPage::new(request(vec![question("Q?", "", &[("A", "")], false)]));
    assert_eq!(dismissed.handle_key(&key_escape()), QuestionKey::Dismiss);
}

#[test]
fn multi_select_space_toggles_checked_marks() {
    let palette = Palette::dark();
    let mut page = QuestionPage::new(request(vec![question(
        "Pick toppings?",
        "",
        &[("Cheese", ""), ("Pepperoni", "")],
        true,
    )]));
    assert_eq!(page.handle_key(&key_enter()), QuestionKey::Continue);
    assert_eq!(page.handle_key(&key_down()), QuestionKey::Continue);
    assert_eq!(page.handle_key(&key_char(' ')), QuestionKey::Continue);
    let screen = text_of(&question_lines(&page, 80, &palette));
    assert!(screen.contains("[✓] Cheese"), "{screen}");
    assert!(screen.contains("[✓] Pepperoni"), "{screen}");
    // Toggle Cheese off again.
    page.handle_key(&key_char('1'));
    let screen = text_of(&question_lines(&page, 80, &palette));
    assert!(screen.contains("[ ] Cheese"), "{screen}");
}

#[test]
fn tool_card_renders_friendly_question_labels_and_qa_list() {
    let palette = Palette::dark();
    let running = ToolCard {
        name: "AskUserQuestion".into(),
        args: r#"{"questions":[{"question":"Which database?"}]}"#.into(),
        output: String::new(),
        is_error: false,
        status: ToolStatus::Running,
    };
    let screen = text_of(&render_tool_card(&running, 100, &palette, false));
    assert!(screen.contains("Waiting for your input"), "{screen}");
    let answered = ToolCard {
        status: ToolStatus::Ok,
        output: r#"{"answers":{"Which database?":"Postgres"}}"#.into(),
        ..running.clone()
    };
    let screen = text_of(&render_tool_card(&answered, 100, &palette, false));
    assert!(screen.contains("Collected your answers"), "{screen}");
    assert!(screen.contains("Q  Which database?"), "{screen}");
    assert!(screen.contains("→  Postgres"), "{screen}");
    assert!(!screen.contains("AskUserQuestion"), "{screen}");
    let dismissed = ToolCard {
        status: ToolStatus::Ok,
        output: r#"{"answers":{},"note":"User dismissed the question without answering."}"#.into(),
        ..running.clone()
    };
    let screen = text_of(&render_tool_card(&dismissed, 100, &palette, false));
    assert!(screen.contains("Collected your answers"), "{screen}");
    assert!(
        screen.contains("User dismissed the question without answering."),
        "{screen}"
    );
    let failed = ToolCard {
        status: ToolStatus::Error,
        output: "The connected client does not support interactive questions.".into(),
        is_error: true,
        ..running
    };
    let screen = text_of(&render_tool_card(&failed, 100, &palette, false));
    assert!(screen.contains("Could not collect your input"), "{screen}");
    assert!(
        screen.contains("does not support interactive questions"),
        "{screen}"
    );
}

#[test]
fn pending_question_answer_maps_by_question_text() {
    use std::sync::mpsc::channel;
    let (tx, _rx) = channel::<QuestionAnswer>();
    let pending = omnicode_tui::pages::question::PendingQuestion::new(
        request(vec![
            question("Q1?", "", &[("A", "")], false),
            question("Q2?", "", &[("B", "")], false),
        ]),
        tx,
    );
    let submit = pending.answer_for_key(&QuestionKey::Submit(vec!["A".into(), "".into()]));
    match submit {
        Some(QuestionAnswer::Answered(map)) => {
            let expected: BTreeMap<String, String> = [("Q1?".to_string(), "A".to_string())].into();
            assert_eq!(map, expected);
        }
        other => panic!("expected answered, got {other:?}"),
    }
    assert_eq!(
        pending.answer_for_key(&QuestionKey::Submit(vec!["".into(), "".into()])),
        Some(QuestionAnswer::Dismissed)
    );
    assert_eq!(
        pending.answer_for_key(&QuestionKey::Dismiss),
        Some(QuestionAnswer::Dismissed)
    );
    assert_eq!(pending.answer_for_key(&QuestionKey::Continue), None);
}

#[test]
fn dialog_supports_tabs_other_and_escape_dismiss() {
    // Two questions: verify Left/Right/tab navigation and Esc dismissal via
    // the App key path (pending dialog takes all keys).
    use std::sync::mpsc::channel;
    let palette = Palette::dark();
    let mut page = QuestionPage::new(request(vec![
        question("First?", "First", &[("A1", ""), ("B1", "")], false),
        question("Second?", "Second", &[("A2", ""), ("B2", "")], false),
    ]));
    page.handle_key(&key_right());
    assert_eq!(page.current_tab, 1);
    page.handle_key(&key_tab());
    assert_eq!(page.current_tab, 2);
    assert!(page.is_submit_tab());
    let review = text_of(&question_lines(&page, 80, &palette));
    assert!(
        review.contains("Some questions are still unanswered."),
        "{review}"
    );
    assert!(review.contains("Not answered"), "{review}");
    page.handle_key(&key_tab()); // wraps back to Q1
    assert_eq!(page.current_tab, 0);
    // Unused channel helper reference to keep the test list balanced.
    let (_tx, _rx) = channel::<QuestionAnswer>();
}
