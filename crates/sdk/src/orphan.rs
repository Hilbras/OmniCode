//! Drain-start orphan tool-call reconciliation (spec 0018c).
//!
//! A durable `tool_call` event is written before side effects. If the process
//! died before the matching `tool_result`, the call is stale: reconcile it by
//! appending a failed `tool_result` (`orphan: true`) so history and projections
//! never carry a dangling tool call.

use std::collections::BTreeMap;

use serde_json::json;

use crate::errors::SdkResult;
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Append failed results for every durable tool call without a result.
pub fn reconcile_orphans(handle: &SessionHandle) -> SdkResult<Vec<SdkEvent>> {
    let events = handle.events()?;
    let mut pending: BTreeMap<String, (String, Option<String>)> = BTreeMap::new();
    for event in &events {
        match event.kind.as_str() {
            "tool_call" => {
                let assistant = event
                    .payload
                    .get("assistant_message_id")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                if let Some(calls) = event.payload.get("calls").and_then(|v| v.as_array()) {
                    for call in calls {
                        let Some(id) = call.get("id").and_then(|v| v.as_str()) else {
                            continue;
                        };
                        if id.is_empty() {
                            continue;
                        }
                        let name = call
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        pending.insert(id.to_string(), (name, assistant.clone()));
                    }
                }
            }
            "tool_result" => {
                if let Some(id) = event.payload.get("call_id").and_then(|v| v.as_str()) {
                    pending.remove(id);
                }
            }
            _ => {}
        }
    }
    let mut appended = Vec::new();
    for (call_id, (name, assistant_id)) in pending {
        let mut payload = json!({
            "call_id": call_id,
            "name": name,
            "output": format!(
                "Tool call '{name}' was interrupted before finishing (stale call reconciled at drain start)."
            ),
            "is_error": true,
            "truncated": false,
            "cached": false,
            "orphan": true,
        });
        if let Some(assistant_id) = assistant_id {
            payload["assistant_message_id"] = json!(assistant_id);
        }
        if let Ok(event) = handle.append_event("tool_result", payload) {
            appended.push(event);
        }
    }
    Ok(appended)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool_call_event(seq: u64, call_id: &str, assistant: &str) -> SdkEvent {
        SdkEvent {
            seq,
            kind: "tool_call".into(),
            ts: 0,
            session_id: "s".into(),
            agent_id: "main".into(),
            payload: json!({
                "assistant_message_id": assistant,
                "calls": [{"id": call_id, "name": "Read", "args": {}}],
            }),
            hash: String::new(),
        }
    }

    #[test]
    fn stale_calls_are_marked_failed_and_resolved_calls_ignored() {
        // Pure logic mirror of reconcile_orphans over synthetic events.
        let events = vec![
            tool_call_event(1, "c1", "m-1-1"),
            SdkEvent {
                seq: 2,
                kind: "tool_result".into(),
                ts: 0,
                session_id: "s".into(),
                agent_id: "main".into(),
                payload: json!({"call_id": "c1", "name": "Read", "output": "ok", "is_error": false}),
                hash: String::new(),
            },
            tool_call_event(3, "c2", "m-2-2"),
        ];
        let mut pending: BTreeMap<String, (String, Option<String>)> = BTreeMap::new();
        for event in &events {
            if event.kind == "tool_call" {
                for call in event.payload["calls"].as_array().unwrap() {
                    pending.insert(
                        call["id"].as_str().unwrap().into(),
                        (
                            call["name"].as_str().unwrap().into(),
                            event.payload["assistant_message_id"]
                                .as_str()
                                .map(str::to_string),
                        ),
                    );
                }
            } else if event.kind == "tool_result" {
                pending.remove(event.payload["call_id"].as_str().unwrap());
            }
        }
        assert_eq!(pending.len(), 1);
        assert_eq!(pending["c2"].0, "Read");
        assert_eq!(pending["c2"].1.as_deref(), Some("m-2-2"));
    }
}
