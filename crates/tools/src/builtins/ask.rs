//! `AskUserQuestion` — structured question dialog to the user.
//!
//! The host provides `ToolContext::ask_user`; without one the tool reports the
//! old "connected client does not support interactive questions" error instead
//! of pretending the question was asked.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::question::{
    QUESTION_UNSUPPORTED_MESSAGE, QuestionAnswer, answered_json, dismissed_json, parse_request,
};
use crate::registry::Registry;

pub const DESCRIPTION: &str = "Use this tool when you need to ask the user questions with structured options during execution. This allows you to:
1. Collect user preferences or requirements before proceeding
2. Resolve ambiguous or underspecified instructions
3. Let the user decide between implementation approaches as you work
4. Present concrete options when multiple valid directions exist

**When NOT to use:**
- When you can infer the answer from context — be decisive and proceed
- Trivial decisions that don't materially affect the outcome

Overusing this tool interrupts the user's flow. Only use it when the user's input genuinely changes your next action.

**Usage notes:**
- Users always have an \"Other\" option for custom input — don't create one yourself
- Use multi_select to allow multiple answers to be selected for a question
- Keep option labels concise (1-5 words), use descriptions for trade-offs and details
- Each question should have 2-4 meaningful, distinct options
- Question texts must be unique across the call, and option labels must be unique within each question
- You can ask 1-4 questions at a time; group related questions to minimize interruptions
- If you recommend a specific option, list it first and append \"(Recommended)\" to its label
- The result is JSON with an `answers` object keyed by question text; each value is the chosen option's label (comma-separated labels for multi_select, or the user's own words if they picked \"Other\"); if `answers` is empty and a `note` says the user dismissed it, they chose not to answer — do not treat this as selecting the recommended option; decide based on context and do not re-ask the same question";

pub const BACKGROUND_UNAVAILABLE_MESSAGE: &str = "Background questions are not available for this agent because TaskList, TaskOutput, and TaskStop are not enabled.";

pub struct AskTool {
    meta: ToolMeta,
}

impl AskTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "AskUserQuestion",
            DESCRIPTION,
            json!({
                "type": "object",
                "properties": {
                    "questions": {
                        "type": "array",
                        "description": "The questions to ask the user (1-4 questions).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "question": {"type": "string", "description": "A specific, actionable question."},
                                "header": {"type": "string", "description": "Short category tag (max 12 chars)."},
                                "body": {"type": "string", "description": "Optional longer context shown above the options."},
                                "multi_select": {"type": "boolean", "description": "Whether the user can select multiple options."},
                                "options": {
                                    "type": "array",
                                    "description": "2-4 meaningful, distinct options (the system adds Other automatically).",
                                    "items": {
                                        "type": "object",
                                        "properties": {
                                            "label": {"type": "string"},
                                            "description": {"type": "string"}
                                        },
                                        "required": ["label"]
                                    }
                                }
                            },
                            "required": ["question"]
                        }
                    },
                    "background": {"type": "boolean", "description": "Ask in the background and return immediately."}
                },
                "required": ["questions"]
            }),
        );
        meta.aliases = vec![
            "ask_user_question".into(),
            "ask_user".into(),
            "question".into(),
        ];
        meta.side_effect = SideEffect::None;
        meta.read_only = true;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(AskTool::new()));
}

#[async_trait]
impl Tool for AskTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        if args.get("background").and_then(|v| v.as_bool()) == Some(true) {
            return ToolResult::err(BACKGROUND_UNAVAILABLE_MESSAGE);
        }
        let request = match parse_request(&ctx.tool_call_id, &args) {
            Ok(request) => request,
            Err(message) => return ToolResult::err(message),
        };
        let Some(callback) = ctx.ask_user.clone() else {
            return ToolResult::err(QUESTION_UNSUPPORTED_MESSAGE);
        };
        let question_count = request.questions.len();
        ctx.emit(crate::contract::ToolUpdate {
            kind: crate::contract::UpdateKind::Status,
            text: format!("asking the user {question_count} question(s)"),
            percent: None,
        });
        let outcome = tokio::task::spawn_blocking(move || callback.ask(request))
            .await
            .unwrap_or(QuestionAnswer::Dismissed);
        match outcome {
            QuestionAnswer::Answered(answers) => ToolResult::ok(answered_json(&answers)),
            QuestionAnswer::Dismissed => ToolResult::ok(dismissed_json()),
            QuestionAnswer::Unsupported => ToolResult::err(QUESTION_UNSUPPORTED_MESSAGE),
        }
    }
}
