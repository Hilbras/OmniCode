//! `/btw` side questions (old `features/btw`): a lightweight forked side
//! conversation that answers directly and may only use the read-only tools
//! `Read`, `Grep`, and `Glob`. The main agent continues independently.

use omnicode_config::Config;
use omnicode_providers::{Message, ModelRequest, Provider, StreamEvent};
use schemars::JsonSchema;
use serde_json::json;

use crate::errors::SdkResult;
use crate::events::SdkEvent;
use crate::runtime::resolve_runtime;
use crate::session::SessionHandle;

/// Old `BTW_READONLY_TOOLS`.
pub const BTW_READONLY_TOOLS: [&str; 3] = ["Read", "Grep", "Glob"];

/// Old `TOOL_CALL_DISABLED_MESSAGE`.
pub const TOOL_CALL_DISABLED_MESSAGE: &str = "Only the read-only tools Read, Grep, and Glob are available for side questions. Other tool calls are disabled.";

/// Old `SIDE_QUESTION_SYSTEM_REMINDER`.
pub const SIDE_QUESTION_SYSTEM_REMINDER: &str = "This is a side-channel conversation with the user. You should answer user questions directly.\n\nIMPORTANT:\n- You are a separate, lightweight instance.\n- The main agent continues independently; do not reference being interrupted.\n- You may use the read-only tools Read, Grep, and Glob to inspect files when\n  the answer depends on current file contents. All other tools are disabled\n  and will be rejected, even though their definitions are visible in this\n  request (they exist only for technical reasons — prompt cache).\n- Prefer answering from what you already know from the conversation and this\n  side-channel conversation; reach for the read-only tools only when needed.\n- Follow-up turns may happen in this side-channel conversation.\n- If you do not know the answer, say so directly.";

/// One side-question exchange result.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, JsonSchema)]
pub struct SideAnswer {
    pub text: String,
    pub thinking: String,
    pub tool_calls: Vec<SideToolCall>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, JsonSchema)]
pub struct SideToolCall {
    pub name: String,
    pub args: serde_json::Value,
}

/// Answer a side question for the session. Reuses the session's conversation
/// history as context, injects the side-question system reminder, exposes
/// only the read-only tools and records the exchange as a durable
/// `note {btw: {...}}` event.
pub fn ask_side_question(
    handle: &SessionHandle,
    config: &Config,
    cwd: &std::path::Path,
    prompt: &str,
) -> SdkResult<SideAnswer> {
    ask_side_question_streaming(handle, config, cwd, prompt, |_| {})
}

/// Streaming variant used by live UIs: `on_event` receives every provider
/// event as it arrives (text/thinking deltas and tool-call fragments), while
/// the final assembled answer is still recorded as the durable `note {btw}`.
pub fn ask_side_question_streaming<F>(
    handle: &SessionHandle,
    config: &Config,
    cwd: &std::path::Path,
    prompt: &str,
    mut on_event: F,
) -> SdkResult<SideAnswer>
where
    F: FnMut(&StreamEvent) + Send,
{
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err(crate::errors::SdkError::config(
            "Provide a question for /btw, e.g. `/btw why does the build fail?`.",
        ));
    }
    let events = handle.events()?;
    let mut history = crate::runtime_history::history_from_events(&events);
    history.push(Message::user(prompt));
    let env_config =
        crate::runtime_config::env_overlay_config(config, handle.model_override().is_some())?;
    let config = env_config.as_ref().unwrap_or(config);
    let model_alias = handle
        .model_override()
        .unwrap_or_else(|| config.model.model.clone());
    let runtime = resolve_runtime(config, handle.home(), &model_alias)?;
    let provider = Provider::new(runtime.provider.clone(), runtime.policy.clone())
        .map_err(|e| crate::errors::SdkError::config(e.to_string()))?
        .with_model_info(runtime.model_info.clone())
        .scoped("aux:btw");
    let registry = omnicode_tools::builtins::registry();
    let tools: Vec<omnicode_providers::ToolSpec> = BTW_READONLY_TOOLS
        .iter()
        .filter_map(|name| registry.resolve(name).map(|e| e.meta.clone()))
        .map(|m| omnicode_providers::ToolSpec {
            name: m.name,
            description: m.description,
            parameters: m.parameters,
        })
        .collect();
    let request = ModelRequest {
        model: runtime.model.clone(),
        messages: history,
        tools,
        system: Some(format!(
            "{}\n\n{SIDE_QUESTION_SYSTEM_REMINDER}",
            crate::plan::system_prompt(cwd, false, None)
        )),
        max_tokens: None,
        effort: None,
        tool_choice: None,
    };
    let mut stream: Vec<StreamEvent> = Vec::new();
    crate::runtime::block_on(provider.stream_with(&request, |event| {
        on_event(&event);
        stream.push(event);
    }))
    .map_err(|e| crate::errors::SdkError::runtime(e.to_string()))?;
    let response = omnicode_providers::adapter::assemble(&stream);
    let answer = SideAnswer {
        text: response.text,
        thinking: response.thinking,
        tool_calls: response
            .tool_calls
            .iter()
            .map(|c| SideToolCall {
                name: c.name.clone(),
                args: c.args.clone(),
            })
            .collect(),
    };
    let _: SdkEvent = handle.append_event(
        "note",
        json!({
            "btw": {
                "prompt": prompt,
                "answer": answer.text,
                "thinking": answer.thinking,
                "tool_calls": answer.tool_calls.iter().map(|c| json!({"name": c.name, "args": c.args})).collect::<Vec<_>>(),
            }
        }),
    )?;
    Ok(answer)
}

/// Whether a tool call name is allowed for side questions.
pub fn side_tool_allowed(name: &str) -> bool {
    BTW_READONLY_TOOLS.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readonly_allowlist_matches_old_set() {
        assert!(side_tool_allowed("Read"));
        assert!(side_tool_allowed("Grep"));
        assert!(side_tool_allowed("Glob"));
        assert!(!side_tool_allowed("Bash"));
        assert!(!side_tool_allowed("Write"));
        assert!(!side_tool_allowed("TodoList"));
        assert!(TOOL_CALL_DISABLED_MESSAGE.contains("Read, Grep, and Glob"));
        assert!(SIDE_QUESTION_SYSTEM_REMINDER.contains("side-channel conversation"));
    }
}
