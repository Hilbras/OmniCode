//! Auxiliary model call funnel (spec 0046a): fail-open observer events
//! (`pre_auxiliary_call` / `post_auxiliary_call`) and pinned-route title
//! generation. Auxiliary calls never run main-loop hooks.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use omnicode_config::Config;
use omnicode_providers::{
    AuxRouteKind, AuxTask, Message, ModelRequest, ModelResponse, Provider, ProviderError,
};
use serde_json::{Value, json};

use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::runtime_config::{ResolvedRuntime, auxiliary_task_configured, resolve_aux_ladder};
use crate::session::SessionHandle;

pub use crate::runtime_config::{ResolvedAuxRuntime, auxiliary_overrides, resolve_aux_runtime};

/// Observer event emitted before every auxiliary provider call.
pub const PRE_AUXILIARY_CALL: &str = "pre_auxiliary_call";
/// Observer event emitted after every auxiliary provider call (success or error).
pub const POST_AUXILIARY_CALL: &str = "post_auxiliary_call";

const TITLE_PROMPT_MAX_CHARS: usize = 2000;
const TITLE_SYSTEM_PROMPT: &str = "You write concise session titles. Reply with only a short \
title of at most eight words. No quotes, no trailing punctuation, no explanation.";

static AUX_CALL_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Run one auxiliary model request through the shared observer funnel.
///
/// Emits `pre_auxiliary_call` before the provider request and
/// `post_auxiliary_call` after it completes or fails. Observer delivery is
/// fail-open (a panicking subscriber is caught) and never changes the call
/// result. Main-loop hooks are never invoked for auxiliary calls.
pub fn call_aux(
    handle: &SessionHandle,
    task: AuxTask,
    route_kind: AuxRouteKind,
    runtime: &ResolvedRuntime,
    provider: &Provider,
    request: &ModelRequest,
) -> Result<ModelResponse, String> {
    let started_at = omnicode_kernel::now_ms();
    let started = Instant::now();
    let counter = AUX_CALL_COUNTER.fetch_add(1, Ordering::Relaxed);
    let request_id = format!("aux-{}-{counter}", std::process::id());
    let base = json!({
        "aux_task": task.as_str(),
        "request_id": request_id,
        "provider": runtime.provider.id,
        "model": runtime.model,
        "base_url": runtime.provider.base_url,
        "route": route_kind.as_str(),
        "streaming": true,
        "started_at": started_at,
        "message_count": request.messages.len(),
        "tool_count": request.tools.len(),
        "max_tokens": request.max_tokens,
    });
    emit_observer(handle, PRE_AUXILIARY_CALL, base.clone());
    let scoped = provider.clone().scoped(format!("aux:{}", task.as_str()));
    let result: Result<ModelResponse, ProviderError> =
        crate::runtime::block_on(async { scoped.complete(request).await });
    let duration_ms = started.elapsed().as_millis() as u64;
    let ended_at = omnicode_kernel::now_ms();
    let mut post = base;
    post["ended_at"] = json!(ended_at);
    post["duration_ms"] = json!(duration_ms);
    match &result {
        Ok(response) => {
            post["error"] = Value::Null;
            post["error_type"] = Value::Null;
            post["finish_reason"] = serde_json::to_value(response.stop).unwrap_or(Value::Null);
            post["response_model"] = Value::Null;
            post["usage"] = json!({
                "input_tokens": response.usage.input_tokens,
                "output_tokens": response.usage.output_tokens,
                "cache_read_tokens": response.usage.cache_read_tokens,
                "cache_write_tokens": response.usage.cache_write_tokens,
                "prompt_tokens": response.usage.prompt_tokens(),
                "context_tokens": response.usage.context_tokens(),
            });
            post["assistant_content_chars"] = json!(response.text.chars().count());
            post["assistant_tool_call_count"] = json!(response.tool_calls.len());
        }
        Err(error) => {
            post["error"] = json!(error.to_string());
            post["error_type"] = json!(aux_error_type(error));
            post["finish_reason"] = Value::Null;
            post["response_model"] = Value::Null;
            post["usage"] = Value::Null;
            post["assistant_content_chars"] = json!(0);
            post["assistant_tool_call_count"] = json!(0);
        }
    }
    emit_observer(handle, POST_AUXILIARY_CALL, post);
    result.map_err(|error| error.to_string())
}

fn aux_error_type(error: &ProviderError) -> &'static str {
    match error {
        ProviderError::CredentialPoolExhausted { .. } => "credential_pool_exhausted",
        ProviderError::StreamStalled { .. } => "stream_stalled",
        _ => "provider_error",
    }
}

/// Emit an ephemeral observer event without letting a subscriber break the
/// auxiliary call.
fn emit_observer(handle: &SessionHandle, kind: &str, payload: Value) {
    let handle = handle.clone();
    let kind = kind.to_string();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        handle.emit_ephemeral(&kind, payload);
    }));
}

/// Generate and apply a model title for the first real user prompt when an
/// explicit `[auxiliary.title]` route block is configured (pinned fields or
/// auto-route placeholders/effort overrides).
///
/// An absent title block keeps the deterministic instant title without an
/// extra main-model call. Fail-open: missing config, provider errors and
/// malformed output leave the existing title untouched and return `None`.
/// Never fires main-loop hooks.
pub fn generate_title_if_configured(handle: &SessionHandle, config: &Config) -> Option<SdkEvent> {
    try_generate_title(handle, config).ok().flatten()
}

/// Runtime turn hook wrapper (kept short for the turn executor call site).
pub(crate) fn title_event(handle: &SessionHandle, config: &Config) -> Option<SdkEvent> {
    generate_title_if_configured(handle, config)
}

fn try_generate_title(handle: &SessionHandle, config: &Config) -> SdkResult<Option<SdkEvent>> {
    let task = AuxTask::Title;
    if !auxiliary_task_configured(config, task) {
        return Ok(None);
    }
    let id = handle.id();
    let meta = handle.with_store(|s| s.open_session(&id).map_err(SdkError::from))?;
    if meta.custom_title {
        return Ok(None);
    }
    let events = handle.events()?;
    if events.iter().any(|event| {
        event.kind == "session_renamed"
            && event.payload.get("source").and_then(Value::as_str) == Some("auxiliary")
    }) {
        return Ok(None);
    }
    let real_prompts: Vec<&SdkEvent> = events
        .iter()
        .filter(|event| {
            event.kind == "prompt_submitted"
                && event.payload.get("synthetic").and_then(Value::as_bool) != Some(true)
                && event.payload.get("hidden").and_then(Value::as_bool) != Some(true)
        })
        .collect();
    if real_prompts.len() != 1 {
        return Ok(None);
    }
    let raw_prompt = real_prompts[0]
        .payload
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if raw_prompt.is_empty() {
        return Ok(None);
    }
    let prompt: String = raw_prompt.chars().take(TITLE_PROMPT_MAX_CHARS).collect();
    let Ok(candidates) = resolve_aux_ladder(config, handle.home(), task) else {
        return Ok(None);
    };
    for resolved in candidates {
        let Ok(provider) = Provider::new(
            resolved.runtime.provider.clone(),
            resolved.runtime.policy.clone(),
        ) else {
            continue;
        };
        let provider = provider.with_model_info(resolved.runtime.model_info.clone());
        let request = ModelRequest {
            model: resolved.runtime.model.clone(),
            messages: vec![Message::user(format!(
                "Generate a concise title for a conversation that starts with this user request:\n\n{prompt}"
            ))],
            tools: Vec::new(),
            system: Some(TITLE_SYSTEM_PROMPT.to_string()),
            max_tokens: Some(64),
            effort: (!resolved.runtime.effort.trim().is_empty())
                .then(|| resolved.runtime.effort.clone()),
            tool_choice: None,
        };
        let Ok(response) = call_aux(
            handle,
            task,
            resolved.kind,
            &resolved.runtime,
            &provider,
            &request,
        ) else {
            continue;
        };
        let Some(title) = clean_title(&response.text) else {
            continue;
        };
        let applied =
            handle.with_store(|s| s.apply_generated_title(&id, &title).map_err(SdkError::from))?;
        let Some((meta, record)) = applied else {
            return Ok(None);
        };
        if let Ok(mut slot) = handle.meta.lock() {
            *slot = meta;
        }
        let event = SdkEvent::from(&record);
        handle.emit_record(&record);
        return Ok(Some(event));
    }
    Ok(None)
}

/// Normalize one model title line: strip quotes/backticks/markdown and a
/// leading `Title:` label, collapse whitespace, cap at 200 chars.
fn clean_title(raw: &str) -> Option<String> {
    let line = raw.lines().map(str::trim).find(|line| !line.is_empty())?;
    let stripped = line
        .trim_matches(|c| matches!(c, '"' | '\'' | '`' | '*'))
        .trim();
    let mut owned = stripped.to_string();
    let prefixes = ["title:", "session title:"];
    if let Some(prefix) = prefixes.into_iter().find(|prefix| {
        owned
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    }) {
        let rest = owned.get(prefix.len()..).unwrap_or("").trim();
        owned = rest
            .trim_matches(|c| matches!(c, '"' | '\'' | '`' | '*'))
            .trim()
            .to_string();
    }
    let collapsed = owned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    Some(collapsed.chars().take(200).collect())
}
