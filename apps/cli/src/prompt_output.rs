//! Print-mode output rendering (spec 0027b): text transcript blocks on
//! stdout/stderr and NDJSON `stream-json` lines.

use omnicode_sdk::Turn;
use omnicode_sdk::tools::goal::GoalState;
use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Text,
    StreamJson,
}

impl OutputFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "text" => Some(Self::Text),
            "stream-json" => Some(Self::StreamJson),
            _ => None,
        }
    }
}

/// Writer for one print-mode run (possibly several turns).
pub struct PromptWriter {
    format: OutputFormat,
    assistant_text: String,
    tool_calls: Vec<Value>,
    last_assistant: String,
}

impl PromptWriter {
    pub fn new(format: OutputFormat) -> Self {
        Self {
            format,
            assistant_text: String::new(),
            tool_calls: Vec::new(),
            last_assistant: String::new(),
        }
    }

    fn emit_line(&self, value: &Value) {
        if let Ok(line) = serde_json::to_string(value) {
            println!("{line}");
        }
    }

    pub fn write_version(&self, version: &str) {
        match self.format {
            OutputFormat::StreamJson => self.emit_line(&json!({
                "role": "meta",
                "type": "system.version",
                "version": version,
            })),
            OutputFormat::Text => eprintln!("omnicode version {version}"),
        }
    }

    /// Render one turn's events in order.
    pub fn write_turn(&mut self, turn: &Turn) {
        for event in &turn.events {
            match event.kind.as_str() {
                "assistant_message" => self.on_assistant_message(&event.payload),
                "tool_call" => self.on_tool_call(&event.payload),
                "tool_result" => self.on_tool_result(&event.payload),
                "note" => self.on_note(&event.payload),
                _ => {}
            }
        }
        self.flush_assistant();
    }

    fn on_assistant_message(&mut self, payload: &Value) {
        let thinking = payload
            .get("thinking")
            .and_then(Value::as_str)
            .unwrap_or("");
        let text = payload.get("text").and_then(Value::as_str).unwrap_or("");
        match self.format {
            OutputFormat::StreamJson => {
                // Thinking is excluded from stream-json output.
                self.assistant_text.push_str(text);
            }
            OutputFormat::Text => {
                if !thinking.trim().is_empty() {
                    write_block_stderr(thinking);
                }
                if !text.trim().is_empty() {
                    write_block_stdout(text);
                    self.last_assistant = text.to_string();
                }
            }
        }
    }

    fn on_tool_call(&mut self, payload: &Value) {
        let Some(calls) = payload.get("calls").and_then(Value::as_array) else {
            return;
        };
        for call in calls {
            let id = call.get("id").and_then(Value::as_str).unwrap_or("call");
            let name = call.get("name").and_then(Value::as_str).unwrap_or("tool");
            let args = call.get("args").cloned().unwrap_or(Value::Null);
            match self.format {
                OutputFormat::StreamJson => {
                    let arguments = match &args {
                        Value::String(text) => text.clone(),
                        other => serde_json::to_string(other).unwrap_or_default(),
                    };
                    self.tool_calls.push(json!({
                        "type": "function",
                        "id": id,
                        "function": {"name": name, "arguments": arguments},
                    }));
                }
                OutputFormat::Text => {
                    let args_text = match &args {
                        Value::Null => String::new(),
                        Value::Object(map) if map.is_empty() => String::new(),
                        other => other.to_string(),
                    };
                    let line = if args_text.is_empty() {
                        format!("tool {name}")
                    } else {
                        format!("tool {name} {args_text}")
                    };
                    write_block_stderr(&line);
                }
            }
        }
    }

    fn on_tool_result(&mut self, payload: &Value) {
        let call_id = payload
            .get("call_id")
            .or_else(|| payload.get("tool_call_id"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let name = payload
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("tool");
        let output = match payload.get("output") {
            Some(Value::String(text)) => text.clone(),
            Some(other) => other.to_string(),
            None => String::new(),
        };
        let is_error = payload
            .get("is_error")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        match self.format {
            OutputFormat::StreamJson => {
                self.flush_assistant();
                self.emit_line(&json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": output,
                }));
            }
            OutputFormat::Text => {
                let label = if is_error { "tool error" } else { "tool" };
                if output.trim().is_empty() {
                    write_block_stderr(&format!("{label} {name}"));
                } else {
                    write_block_stderr(&format!("{label} {name}: {output}"));
                }
            }
        }
    }

    fn on_note(&mut self, payload: &Value) {
        if let Some(error) = payload.get("error").and_then(Value::as_str) {
            eprintln!("error: {error}");
        }
    }

    /// Flush the buffered assistant message (stream-json only; text mode
    /// prints as events arrive).
    pub fn flush_assistant(&mut self) {
        if self.format != OutputFormat::StreamJson {
            return;
        }
        if self.assistant_text.is_empty() && self.tool_calls.is_empty() {
            return;
        }
        if !self.assistant_text.is_empty() {
            self.last_assistant = self.assistant_text.clone();
        }
        let mut message = Map::new();
        message.insert("role".into(), Value::String("assistant".into()));
        if !self.assistant_text.is_empty() {
            message.insert(
                "content".into(),
                Value::String(std::mem::take(&mut self.assistant_text)),
            );
        }
        if !self.tool_calls.is_empty() {
            message.insert(
                "tool_calls".into(),
                Value::Array(std::mem::take(&mut self.tool_calls)),
            );
        }
        self.emit_line(&Value::Object(message));
    }

    /// The assistant answer text used for `--json-schema` validation.
    pub fn assistant_text(&self) -> String {
        if self.assistant_text.is_empty() {
            self.last_assistant.clone()
        } else {
            self.assistant_text.clone()
        }
    }

    pub fn finish(&mut self) {
        self.flush_assistant();
    }

    /// Goal summary line (stream-json stdout) or text line (stderr).
    pub fn write_goal_summary(&self, goal: Option<&GoalState>) {
        let now = omnicode_kernel::now_ms() as u64;
        match self.format {
            OutputFormat::StreamJson => {
                let (goal_id, status, reason, turns, tokens, wall) = match goal {
                    Some(goal) => (
                        Some(goal.goal_id.clone()),
                        Some(goal.status.as_str().to_string()),
                        goal.terminal_reason.clone(),
                        Some(goal.turns_used),
                        Some(goal.tokens_used),
                        Some(goal.live_wall_clock_ms(now)),
                    ),
                    None => (None, None, None, None, None, None),
                };
                self.emit_line(&json!({
                    "type": "goal.summary",
                    "goalId": goal_id,
                    "status": status,
                    "reason": reason,
                    "turnsUsed": turns,
                    "tokensUsed": tokens,
                    "wallClockMs": wall,
                }));
            }
            OutputFormat::Text => {
                let text = match goal {
                    None => "Goal: no goal found.".to_string(),
                    Some(goal) => {
                        let mut parts = vec![format!("Goal [{}]", goal.status.as_str())];
                        if let Some(reason) = &goal.terminal_reason {
                            parts.push(reason.clone());
                        }
                        format!(
                            "{} (turns: {}, tokens: {})",
                            parts.join(": "),
                            goal.turns_used,
                            goal.tokens_used
                        )
                    }
                };
                eprintln!("{text}");
            }
        }
    }

    pub fn write_resume_hint(&self, session_id: &str) {
        let command = format!("omnicode -r {session_id}");
        let content = format!("To resume this session: {command}");
        match self.format {
            OutputFormat::StreamJson => self.emit_line(&json!({
                "role": "meta",
                "type": "session.resume_hint",
                "session_id": session_id,
                "command": command,
                "content": content,
            })),
            OutputFormat::Text => eprintln!("{content}"),
        }
    }
}

/// Transcript block: `• ` first line, two-space indent on continuation lines,
/// blank line after.
fn render_block(text: &str) -> String {
    let trimmed = text.trim_end_matches('\n');
    let mut out = String::from("• ");
    for (index, line) in trimmed.split('\n').enumerate() {
        if index > 0 {
            out.push_str("\n  ");
        }
        out.push_str(line);
    }
    out.push_str("\n\n");
    out
}

fn write_block_stdout(text: &str) {
    print!("{}", render_block(text));
}

fn write_block_stderr(text: &str) {
    eprint!("{}", render_block(text));
}
