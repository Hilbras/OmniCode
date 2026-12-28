//! Tool-result normalization and `execute.after` hooks (spec 0021d).
//!
//! Canonical result laws: success = canonical model-facing `content` plus
//! optional validated machine `output` and optional compact bounded
//! `metadata`; failure = error content with at most one bounded snapshot and
//! no machine output. Content is bounded head+tail with managed spill;
//! metadata is bounded independently. Hooks see the canonical bounded result
//! (including managed spill paths) and their output is re-normalized.

use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

use crate::contract::{ToolMeta, ToolResult, validate_against};
use crate::truncate::{DEFAULT_MAX_CHARS, is_native_media, truncate_head_tail};

/// Maximum serialized size of UI metadata (bounded independently of content).
pub const METADATA_MAX_BYTES: usize = 4096;

/// Identity of the executed call handed to `execute.after` hooks.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCallInfo {
    pub call_id: String,
    pub name: String,
    pub args: Value,
}

/// Hook run after a tool executes and its result is normalized. Hooks receive
/// the canonical bounded outcome (with managed spill paths) and return the
/// possibly transformed result, which is re-normalized immediately after.
pub type AfterToolHook = Arc<dyn Fn(&ToolCallInfo, ToolResult) -> ToolResult + Send + Sync>;

/// Validate machine output, bound content/metadata, and enforce canonical
/// success/failure shape.
pub fn normalize_result(
    meta: &ToolMeta,
    mut result: ToolResult,
    spill_dir: Option<&Path>,
) -> ToolResult {
    if result.is_error {
        result.output = None;
    } else if let Some(schema) = &meta.output_schema
        && let Some(output) = &result.output
    {
        let issues = validate_against(schema, output);
        if !issues.is_empty() {
            let mut err = ToolResult::err(format!(
                "invalid tool output for '{}': {}",
                meta.name,
                issues.join("; ")
            ));
            err.metadata = result.metadata.take();
            return bound_metadata(err);
        }
    }
    let limit = meta.max_output_bytes.unwrap_or(DEFAULT_MAX_CHARS);
    if !result.is_error
        && !is_native_media(&result.content)
        && result.content.chars().count() > limit
    {
        match truncate_head_tail(&result.content, limit, spill_dir) {
            Ok((content, truncated, spill)) => {
                result.content = content;
                result.truncated |= truncated;
                if spill.is_some() {
                    result.spill = spill;
                }
            }
            Err(err) => {
                let mut failed =
                    ToolResult::err(format!("failed to retain truncated output: {err}"));
                failed.truncated = true;
                return failed;
            }
        }
    }
    bound_metadata(result)
}

fn bound_metadata(mut result: ToolResult) -> ToolResult {
    if let Some(metadata) = &result.metadata {
        let bytes = serde_json::to_string(metadata)
            .map(|text| text.len())
            .unwrap_or(usize::MAX);
        if bytes > METADATA_MAX_BYTES {
            result.metadata = Some(serde_json::json!({
                "truncated": true,
                "original_bytes": bytes,
            }));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn meta(schema: Option<Value>) -> ToolMeta {
        let mut meta = ToolMeta::new("Test", "d", json!({"type": "object"}));
        meta.output_schema = schema;
        meta
    }

    #[test]
    fn validates_output_clears_on_error_and_bounds_metadata() {
        let schema = json!({"type": "object", "properties": {"n": {"type": "integer"}}});
        let good = normalize_result(
            &meta(Some(schema.clone())),
            ToolResult::ok("ok").with_output(json!({"n": 1})),
            None,
        );
        assert!(!good.is_error);
        assert_eq!(good.output, Some(json!({"n": 1})));
        let invalid = normalize_result(
            &meta(Some(schema)),
            ToolResult::ok("ok").with_output(json!({"n": "bad"})),
            None,
        );
        assert!(invalid.is_error);
        assert!(invalid.output.is_none());
        assert!(
            invalid.content.contains("invalid tool output"),
            "{}",
            invalid.content
        );

        let err = normalize_result(
            &meta(None),
            ToolResult::err("boom").with_output(json!({"x": 1})),
            None,
        );
        assert!(err.is_error && err.output.is_none());

        let big = "x".repeat(METADATA_MAX_BYTES + 1);
        let bounded = normalize_result(
            &meta(None),
            ToolResult::ok("ok").with_metadata(json!({"big": big})),
            None,
        );
        let metadata = bounded.metadata.unwrap();
        assert_eq!(metadata["truncated"], true);
    }
}
