//! Build one model request for a turn step (spec 0043 shape normalization).

use omnicode_providers::{ModelRequest, ToolChoice, ToolSpec};

use crate::{AgentConfig, Message, build_request};

/// Build a provider request from the current history/tools, applying the
/// request projector, strict message-shape normalization, and the final-step
/// `tool_choice: none` constraint.
pub(crate) fn build_step_request(
    config: &AgentConfig,
    history: &[Message],
    tools: &[ToolSpec],
    final_step: bool,
) -> ModelRequest {
    let mut request = build_request(config, history, tools);
    if let Some(project) = &config.project_request {
        project(&mut request.messages);
    }
    request.messages = crate::normalize_message_shape(&request.messages);
    crate::assert_message_shape(&request.messages);
    if final_step {
        // Keep the cached tool prefix advertised but forbid another tool batch:
        // the step budget is exhausted on this call.
        request.tool_choice = Some(ToolChoice::None);
    }
    request
}
