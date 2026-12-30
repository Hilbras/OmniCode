//! Rebuild a child agent's isolated conversation history from its own wire
//! records (used by `resume`).

use omnicode_protocol::EventRecord;
use omnicode_providers::{Block, Message, MessageOrigin, Role};
use serde_json::json;

pub fn child_history(records: &[EventRecord]) -> Vec<Message> {
    let mut history: Vec<Message> = Vec::new();
    let mut pending_tool_results: Vec<Block> = Vec::new();
    for record in records {
        match record.kind.as_str() {
            "prompt_submitted" | "prompt_steered" | "steer_delivered" => {
                flush_tool_results(&mut history, &mut pending_tool_results);
                if let Some(text) = record
                    .payload
                    .get("text")
                    .and_then(|v| v.as_str())
                    .filter(|text| !text.is_empty())
                {
                    history.push(Message::user(text));
                }
            }
            "assistant_message" => {
                flush_tool_results(&mut history, &mut pending_tool_results);
                let mut blocks = Vec::new();
                if let Some(thinking) = record
                    .payload
                    .get("thinking")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    let signature = record
                        .payload
                        .get("thinking_signature")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    blocks.push(Block::Thinking {
                        text: thinking.to_string(),
                        signature,
                    });
                }
                if let Some(items) = record
                    .payload
                    .get("compaction_items")
                    .and_then(|v| v.as_array())
                {
                    for item in items {
                        let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
                        let encrypted = item
                            .get("encrypted_content")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        if !encrypted.is_empty() {
                            blocks.push(Block::Compaction {
                                id: id.to_string(),
                                encrypted_content: encrypted.to_string(),
                            });
                        }
                    }
                }
                if let Some(text) = record
                    .payload
                    .get("text")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    blocks.push(Block::Text {
                        text: text.to_string(),
                    });
                }
                if let Some(calls) = record.payload.get("tool_calls").and_then(|v| v.as_array()) {
                    for call in calls {
                        blocks.push(Block::ToolCall {
                            id: call
                                .get("id")
                                .and_then(|v| v.as_str())
                                .unwrap_or("call")
                                .to_string(),
                            name: call
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            args: call.get("args").cloned().unwrap_or(json!({})),
                        });
                    }
                }
                if !blocks.is_empty() {
                    history.push(Message {
                        role: Role::Assistant,
                        blocks,
                        origin: MessageOrigin::User,
                    });
                }
            }
            "tool_result" => {
                let call_id = record
                    .payload
                    .get("call_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let name = record
                    .payload
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let content = record
                    .payload
                    .get("output")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let is_error = record
                    .payload
                    .get("is_error")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                pending_tool_results.push(Block::ToolResult {
                    call_id,
                    name,
                    content,
                    is_error,
                });
            }
            _ => {}
        }
    }
    flush_tool_results(&mut history, &mut pending_tool_results);
    history
}

fn flush_tool_results(history: &mut Vec<Message>, pending: &mut Vec<Block>) {
    if pending.is_empty() {
        return;
    }
    history.push(Message {
        role: Role::Tool,
        blocks: std::mem::take(pending),
        origin: MessageOrigin::User,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use omnicode_protocol::EventRecord;

    fn rec(kind: &str, payload: serde_json::Value) -> EventRecord {
        EventRecord::new("s-1", "agent-1", kind, 1, payload)
    }

    #[test]
    fn rebuilds_prompt_assistant_and_tool_results() {
        let records = vec![
            rec("prompt_submitted", json!({"text": "do it"})),
            rec(
                "assistant_message",
                json!({"text": "calling", "tool_calls": [{"id": "c1", "name": "Read", "args": {"path": "a"}}]}),
            ),
            rec(
                "tool_result",
                json!({"call_id": "c1", "name": "Read", "output": "body", "is_error": false}),
            ),
            rec("assistant_message", json!({"text": "done"})),
            rec("prompt_submitted", json!({"text": "again"})),
        ];
        let history = child_history(&records);
        assert_eq!(history.len(), 5);
        assert_eq!(history[0].role, Role::User);
        assert_eq!(history[2].role, Role::Tool);
        assert_eq!(history[3].role, Role::Assistant);
    }
}
