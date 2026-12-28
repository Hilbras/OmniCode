//! Provider + approval hooks handed to the agent loop for one prompt turn.

use std::sync::{Arc, Mutex};

use omnicode_agent::{AgentEvent, ApprovalOutcome, ApprovalPrompt, TurnHooks};
use omnicode_providers::{ModelRequest, Provider, StreamEvent};
use serde_json::json;

use crate::approvals::{ApprovalHandler, ApprovalResponse};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Model + approval hooks bound to a live provider.
pub(crate) struct ProviderHooks {
    pub(crate) provider: Provider,
    pub(crate) effort: Option<String>,
    pub(crate) approval: ApprovalHandler,
    pub(crate) handle: SessionHandle,
    pub(crate) appended: Arc<Mutex<Vec<SdkEvent>>>,
}

impl TurnHooks for ProviderHooks {
    fn model_call(
        &self,
        request: ModelRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>,
    > {
        Box::pin(async move {
            let mut request = request;
            request.effort = self.effort.clone();
            let handle = self.handle.clone();
            let mut collected: Vec<StreamEvent> = Vec::new();
            let result =
                self.provider
                    .stream_with(&request, |event| {
                        match &event {
                            StreamEvent::TextDelta { text } => {
                                handle.emit_ephemeral("assistant_delta", json!({ "text": text }))
                            }
                            StreamEvent::ThinkingDelta { text } => handle
                                .emit_ephemeral("assistant_delta", json!({ "thinking": text })),
                            StreamEvent::ToolCallDelta {
                                id,
                                name,
                                arguments_part,
                            } => handle.emit_ephemeral(
                                "tool_call_delta",
                                json!({
                                    "id": id,
                                    "name": name,
                                    "arguments_part": arguments_part,
                                }),
                            ),
                            _ => {}
                        }
                        collected.push(event);
                    })
                    .await;
            match result {
                Ok(_) => Ok(collected),
                Err(err) => Err(err.into_model_call_failure(collected).encode()),
            }
        })
    }

    fn approve(
        &self,
        prompt: ApprovalPrompt,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ApprovalOutcome> + Send + '_>> {
        let handler = self.approval.clone();
        Box::pin(async move {
            let req = crate::approvals::ApprovalRequest {
                tool_call_id: prompt.tool_call_id,
                tool_name: prompt.tool_name,
                action: prompt.action,
                args: prompt.args,
                session_id: None,
                turn_id: None,
            };
            // Run the (possibly UI-blocking) approval handler off the async
            // runtime thread so cancellation can interrupt the wait.
            let response = tokio::task::spawn_blocking(move || handler(req))
                .await
                .unwrap_or_else(|_| ApprovalResponse::deny("approval handler failed"));
            match response {
                ApprovalResponse {
                    decision: crate::approvals::ApprovalDecision::Allow,
                    ..
                } => ApprovalOutcome::Allow,
                ApprovalResponse {
                    decision: crate::approvals::ApprovalDecision::AllowSession,
                    ..
                } => ApprovalOutcome::AllowSession,
                _ => ApprovalOutcome::Deny,
            }
        })
    }

    fn streams_deltas_live(&self) -> bool {
        // `model_call` emits token deltas as they arrive from the provider.
        true
    }

    fn on_event(&self, event: &AgentEvent) {
        match event.kind.as_str() {
            // Streaming deltas and step markers are transient UI updates: they
            // are streamed live but never written to the durable wire log.
            "assistant_delta" | "turn_step" => {
                self.handle
                    .emit_ephemeral(&event.kind, event.payload.clone());
            }
            _ => {
                let Ok(ev) = self.handle.append_event(&event.kind, event.payload.clone()) else {
                    return;
                };
                if let Ok(mut appended) = self.appended.lock() {
                    appended.push(ev);
                }
                if event.kind == "steer_delivered" {
                    let ids: Vec<String> = event
                        .payload
                        .get("inbox_item_ids")
                        .and_then(|v| v.as_array())
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    for item_id in ids {
                        if let Ok(Some(marker)) = self.handle.mark_inbox_delivered(&item_id)
                            && let Ok(mut appended) = self.appended.lock()
                        {
                            appended.push(marker);
                        }
                    }
                }
            }
        }
    }
}
