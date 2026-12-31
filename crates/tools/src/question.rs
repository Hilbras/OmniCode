//! Structured user-question types shared by the tool, agent, SDK and TUI.
//!
//! Mirrors the old `AskUserQuestion` contract: 1-4 questions, each with an
//! optional short header, 0-4 option objects (`label` + `description`), an
//! implicit "Other" free-text choice added by the dialog, and optional
//! multi-select. Answers are a map keyed by the question text.

use std::collections::BTreeMap;
use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One selectable option in a question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QuestionOption {
    pub label: String,
    #[serde(default)]
    pub description: String,
}

/// One question asked to the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QuestionItem {
    pub question: String,
    #[serde(default)]
    pub header: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    #[serde(default)]
    pub multi_select: bool,
    #[serde(default)]
    pub other_label: String,
    #[serde(default)]
    pub other_description: String,
}

/// A complete `AskUserQuestion` request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QuestionRequest {
    #[serde(default)]
    pub tool_call_id: String,
    pub questions: Vec<QuestionItem>,
}

/// Outcome of a question asked to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionAnswer {
    Answered(BTreeMap<String, String>),
    Dismissed,
    Unsupported,
}

/// Blocking callback provided by a host that can show a question dialog.
pub type QuestionCallback = Arc<dyn Fn(QuestionRequest) -> QuestionAnswer + Send + Sync>;

/// Cloneable, `Debug`-friendly question hook carried by configs and tool contexts.
#[derive(Clone)]
pub struct QuestionHook(QuestionCallback);

impl QuestionHook {
    pub fn new(f: impl Fn(QuestionRequest) -> QuestionAnswer + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    pub fn from_callback(callback: QuestionCallback) -> Self {
        Self(callback)
    }

    pub fn ask(&self, request: QuestionRequest) -> QuestionAnswer {
        (self.0)(request)
    }
}

impl std::fmt::Debug for QuestionHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("QuestionHook")
    }
}

pub const QUESTION_UNSUPPORTED_MESSAGE: &str = "The connected client does not support interactive questions. Do NOT call this tool again. Ask the user directly in your text response instead.";

pub const QUESTION_DISMISSED_MESSAGE: &str = "User dismissed the question without answering.";

/// Parse and validate `AskUserQuestion` arguments.
pub fn parse_request(tool_call_id: &str, args: &Value) -> Result<QuestionRequest, String> {
    let Some(list) = args.get("questions").and_then(|v| v.as_array()) else {
        return Err("missing 'questions'".to_string());
    };
    if list.is_empty() {
        return Err("missing 'questions'".to_string());
    }
    if list.len() > 4 {
        return Err("AskUserQuestion accepts at most 4 questions per call.".to_string());
    }
    let mut questions = Vec::with_capacity(list.len());
    let mut texts = std::collections::BTreeSet::new();
    for raw in list {
        let question = raw
            .get("question")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "each question must have a non-empty 'question' text".to_string())?
            .to_string();
        if !texts.insert(question.clone()) {
            return Err(format!(
                "Invalid questions: duplicate question text {question:?}. Question texts must be unique across questions, and option labels must be unique within each question. Rephrase the duplicates and call the tool again."
            ));
        }
        let header = raw
            .get("header")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let body = raw
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let mut options = Vec::new();
        let mut labels = std::collections::BTreeSet::new();
        if let Some(arr) = raw.get("options").and_then(|v| v.as_array()) {
            if arr.len() > 4 {
                return Err(format!(
                    "Question {question:?} has too many options (max 4)."
                ));
            }
            for opt in arr {
                let label = opt
                    .get("label")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| format!("option in question {question:?} is missing a label"))?
                    .to_string();
                if !labels.insert(label.clone()) {
                    return Err(format!(
                        "Invalid questions: duplicate option label {label:?} in question {question:?}. Question texts must be unique across questions, and option labels must be unique within each question. Rephrase the duplicates and call the tool again."
                    ));
                }
                let description = opt
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                options.push(QuestionOption { label, description });
            }
        }
        let multi_select = raw
            .get("multi_select")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        questions.push(QuestionItem {
            question,
            header,
            body,
            options,
            multi_select,
            other_label: raw
                .get("other_label")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            other_description: raw
                .get("other_description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        });
    }
    Ok(QuestionRequest {
        tool_call_id: tool_call_id.to_string(),
        questions,
    })
}

/// Successful tool output: `{"answers": {question: answer}}`.
pub fn answered_json(answers: &BTreeMap<String, String>) -> String {
    serde_json::json!({ "answers": answers }).to_string()
}

/// Dismissed tool output: empty answers + explanatory note.
pub fn dismissed_json() -> String {
    serde_json::json!({
        "answers": {},
        "note": QUESTION_DISMISSED_MESSAGE,
    })
    .to_string()
}
