//! Prompt/Stop context rendering for hook results (old `userPrompt.ts`).

use crate::types::{HookAction, HookEvent, HookResult};

/// Render one hook message block (`<hook_result hook_event="...">`).
pub fn render_hook_result(event: HookEvent, message: &str) -> String {
    format!("<hook_result hook_event=\"{event}\">\n{message}\n</hook_result>")
}

/// Context messages appended to the prompt/stop flow from allowed results:
/// exit 0, not timed out, non-empty message (or plain stdout when not JSON).
pub fn context_messages(results: &[HookResult]) -> Vec<String> {
    results
        .iter()
        .filter(|result| result.action != HookAction::Block)
        .filter(|result| !result.timed_out)
        .filter(|result| result.exit_code == Some(0))
        .filter_map(message_of)
        .collect()
}

fn message_of(result: &HookResult) -> Option<String> {
    if let Some(message) = result
        .message
        .as_deref()
        .map(str::trim)
        .filter(|message| !message.is_empty())
    {
        return Some(message.to_string());
    }
    if result.structured_output {
        return None;
    }
    let stdout = result.stdout.trim();
    (!stdout.is_empty()).then(|| stdout.to_string())
}

/// Render the allowed context messages for an event into hook_result blocks.
pub fn rendered_context(event: HookEvent, results: &[HookResult]) -> Vec<String> {
    context_messages(results)
        .into_iter()
        .map(|message| render_hook_result(event, &message))
        .collect()
}

/// Blocking reason for `UserPromptSubmit`: explicit message/reason wins, else
/// the pinned `Blocked by UserPromptSubmit hook`.
pub fn prompt_block_reason(results: &[HookResult]) -> Option<String> {
    let block = results
        .iter()
        .find(|result| result.action == HookAction::Block)?;
    let message = block
        .message
        .as_deref()
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .or_else(|| {
            block
                .reason
                .as_deref()
                .map(str::trim)
                .filter(|reason| !reason.is_empty())
        });
    Some(
        message
            .unwrap_or("Blocked by UserPromptSubmit hook")
            .to_string(),
    )
}
