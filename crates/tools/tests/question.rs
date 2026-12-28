//! AskUserQuestion tool tests: argument parsing/validation, host callback
//! answers, dismissal, unsupported clients and background requests.

use std::collections::BTreeMap;
use std::sync::Arc;

use omnicode_tools::builtins;
use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::question::{
    QUESTION_DISMISSED_MESSAGE, QUESTION_UNSUPPORTED_MESSAGE, QuestionAnswer, QuestionHook,
    parse_request,
};
use omnicode_tools::scheduler::Scheduler;
use serde_json::json;

fn question_args() -> serde_json::Value {
    json!({
        "questions": [{
            "question": "Which database?",
            "header": "Storage",
            "options": [
                {"label": "Postgres", "description": "Relational storage"},
                {"label": "SQLite", "description": "Embedded storage"}
            ],
            "multi_select": false
        }]
    })
}

#[test]
fn parse_request_validates_questions_and_options() {
    let req = parse_request("call_1", &question_args()).unwrap();
    assert_eq!(req.questions.len(), 1);
    assert_eq!(req.questions[0].header, "Storage");
    assert_eq!(req.questions[0].options.len(), 2);
    assert_eq!(req.questions[0].options[0].label, "Postgres");

    assert!(parse_request("c", &json!({})).is_err());
    assert!(parse_request("c", &json!({"questions": []})).is_err());
    let many: Vec<serde_json::Value> = (0..5)
        .map(|i| json!({"question": format!("Q{i}?")}))
        .collect();
    assert!(parse_request("c", &json!({"questions": many})).is_err());
    let dup = json!({"questions": [{"question": "Q?"}, {"question": "Q?"}]});
    let err = parse_request("c", &dup).unwrap_err();
    assert!(err.contains("duplicate question text"), "{err}");
    let dup_opt = json!({
        "questions": [{
            "question": "Q?",
            "options": [{"label": "A"}, {"label": "A"}]
        }]
    });
    let err = parse_request("c", &dup_opt).unwrap_err();
    assert!(err.contains("duplicate option label"), "{err}");
    // Questions without options are accepted (free-form Other only).
    let free = parse_request("c", &json!({"questions": [{"question": "Anything?"}]})).unwrap();
    assert!(free.questions[0].options.is_empty());
}

#[tokio::test]
async fn tool_returns_answers_from_host_callback() {
    let dir = tempfile::tempdir().unwrap();
    let registry = Arc::new(builtins::registry());
    let scheduler = Scheduler::new();
    let mut ctx = ToolContext::new(dir.path());
    ctx.ask_user = Some(QuestionHook::new(|req| {
        assert_eq!(req.tool_call_id, "call_q");
        let mut answers = BTreeMap::new();
        answers.insert(req.questions[0].question.clone(), "Postgres".into());
        QuestionAnswer::Answered(answers)
    }));
    let out = scheduler
        .run_one(
            &registry,
            &CallRequest {
                call_id: "call_q".into(),
                name: "AskUserQuestion".into(),
                args: question_args(),
            },
            &ctx,
        )
        .await;
    assert!(!out.is_error, "{}", out.content);
    let parsed: serde_json::Value = serde_json::from_str(&out.content).unwrap();
    assert_eq!(parsed["answers"]["Which database?"], "Postgres");
}

#[tokio::test]
async fn tool_dismissal_and_error_paths() {
    let dir = tempfile::tempdir().unwrap();
    let registry = Arc::new(builtins::registry());
    let scheduler = Scheduler::new();

    // Dismissed by the user.
    let mut ctx = ToolContext::new(dir.path());
    ctx.ask_user = Some(QuestionHook::new(|_| QuestionAnswer::Dismissed));
    let out = scheduler
        .run_one(
            &registry,
            &CallRequest {
                call_id: "c1".into(),
                name: "AskUserQuestion".into(),
                args: question_args(),
            },
            &ctx,
        )
        .await;
    assert!(!out.is_error, "{}", out.content);
    let parsed: serde_json::Value = serde_json::from_str(&out.content).unwrap();
    assert_eq!(parsed["answers"], json!({}));
    assert_eq!(parsed["note"], QUESTION_DISMISSED_MESSAGE);

    // Unsupported client (no callback).
    let ctx_plain = ToolContext::new(dir.path());
    let out = scheduler
        .run_one(
            &registry,
            &CallRequest {
                call_id: "c2".into(),
                name: "AskUserQuestion".into(),
                args: question_args(),
            },
            &ctx_plain,
        )
        .await;
    assert!(out.is_error);
    assert_eq!(out.content, QUESTION_UNSUPPORTED_MESSAGE);

    // Callback reporting unsupported mid-flight.
    let mut ctx_unsupported = ToolContext::new(dir.path());
    ctx_unsupported.ask_user = Some(QuestionHook::new(|_| QuestionAnswer::Unsupported));
    let out = scheduler
        .run_one(
            &registry,
            &CallRequest {
                call_id: "c3".into(),
                name: "AskUserQuestion".into(),
                args: question_args(),
            },
            &ctx_unsupported,
        )
        .await;
    assert!(out.is_error);
    assert_eq!(out.content, QUESTION_UNSUPPORTED_MESSAGE);

    // Background questions are not available.
    let mut ctx_bg = ToolContext::new(dir.path());
    ctx_bg.ask_user = Some(QuestionHook::new(|_| QuestionAnswer::Dismissed));
    let out = scheduler
        .run_one(
            &registry,
            &CallRequest {
                call_id: "c4".into(),
                name: "AskUserQuestion".into(),
                args: json!({"questions": [{"question": "Q?"}], "background": true}),
            },
            &ctx_bg,
        )
        .await;
    assert!(out.is_error);
    assert!(
        out.content
            .contains("Background questions are not available")
    );
}
