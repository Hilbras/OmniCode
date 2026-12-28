//! Per-tool output limiting + managed spill (spec 0018c).

use omnicode_tools::registry::Registry;
use omnicode_tools::{CallRequest, ToolResult, truncate};

use crate::AgentConfig;

/// Apply the tool's output limit with head+tail truncation and managed spill.
/// Failure to retain the full output is an operational error result.
pub(crate) fn apply_output_limit(
    registry: &Registry,
    config: &AgentConfig,
    call: &CallRequest,
    mut result: ToolResult,
) -> ToolResult {
    if result.is_error || truncate::is_native_media(&result.content) {
        return result;
    }
    let limit = registry
        .resolve(&call.name)
        .and_then(|entry| entry.meta.max_output_bytes)
        .unwrap_or(truncate::DEFAULT_MAX_CHARS);
    if result.content.chars().count() <= limit {
        return result;
    }
    match truncate::truncate_head_tail(&result.content, limit, config.spill_dir.as_deref()) {
        Ok((output, truncated, spill)) => {
            result.content = output;
            result.truncated = truncated;
            result.spill = spill;
            result
        }
        Err(err) => {
            result.is_error = true;
            result.content = format!("failed to retain truncated output: {err}");
            result.truncated = true;
            result.spill = None;
            result
        }
    }
}
