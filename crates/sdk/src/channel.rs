//! Channel transport SPI: `call(method, params) -> result`, plus a dispatcher that
//! serves the SDK methods over JSON-RPC for memory and stdio channels.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::approvals::ApprovalResponse;
use crate::errors::{ErrorCategory, SdkError};
use crate::harness::Harness;
use crate::wire::{ALL, Capabilities, Method, RpcRequest, RpcResponse, codes};

/// A transport-neutral RPC channel.
#[async_trait]
pub trait Channel: Send + Sync {
    async fn call(&self, method: &str, params: Value) -> Result<Value, SdkError>;
}

/// In-process channel: calls the dispatcher directly (no JSON).
pub struct MemoryChannel {
    handler: Arc<Dispatcher>,
}

impl MemoryChannel {
    pub fn new(harness: Arc<Harness>) -> Self {
        Self {
            handler: Arc::new(Dispatcher::new(harness)),
        }
    }

    pub fn from_dispatcher(handler: Arc<Dispatcher>) -> Self {
        Self { handler }
    }
}

#[async_trait]
impl Channel for MemoryChannel {
    async fn call(&self, method: &str, params: Value) -> Result<Value, SdkError> {
        self.handler.dispatch(method, params).await
    }
}

/// Shared JSON-RPC dispatcher used by every transport (memory, stdio, future UDS/WS).
pub struct Dispatcher {
    harness: Arc<Harness>,
}

impl Dispatcher {
    pub fn new(harness: Arc<Harness>) -> Self {
        Self { harness }
    }

    /// Handle one JSON-RPC request frame.
    pub async fn handle_frame(&self, req: &RpcRequest) -> RpcResponse {
        let id = req.id.clone().unwrap_or(Value::Null);
        match self.dispatch(&req.method, req.params.clone()).await {
            Ok(result) => RpcResponse::ok(id, result),
            Err(e)
                if e.category == ErrorCategory::Config || e.category == ErrorCategory::Runtime =>
            {
                RpcResponse::err(
                    id,
                    codes::INVALID_PARAMS,
                    e.message.clone(),
                    Some(serde_json::to_value(&e).unwrap_or(Value::Null)),
                )
            }
            Err(e) => RpcResponse::err(
                id,
                codes::INTERNAL_ERROR,
                e.message.clone(),
                Some(serde_json::to_value(&e).unwrap_or(Value::Null)),
            ),
        }
    }

    /// Dispatch a method call.
    pub async fn dispatch(&self, method: &str, params: Value) -> Result<Value, SdkError> {
        let Some(m) = Method::parse(method) else {
            return Err(SdkError::config(format!("unknown method '{method}'"))
                .with_code("method_not_found"));
        };
        match m {
            Method::Capabilities => serde_json::to_value(Capabilities::default())
                .map_err(|e| SdkError::internal(e.to_string())),
            Method::SessionCreate => {
                let title = params
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("New Session");
                let work_dir = params
                    .get("work_dir")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let h = self.harness.create_session_in(title, work_dir)?;
                Ok(json!({ "meta": h.meta() }))
            }
            Method::SessionList => {
                let list = self.harness.list_sessions()?;
                Ok(json!({ "sessions": list }))
            }
            Method::SessionGet => {
                let id = required_str(&params, "id")?;
                let h = self.harness.get_session(&id)?;
                Ok(json!({ "meta": h.meta(), "last_seq": h.last_seq()? }))
            }
            Method::SessionRename => {
                let id = required_str(&params, "id")?;
                let title = required_str(&params, "title")?;
                let h = self.harness.get_session(&id)?;
                Ok(json!({ "meta": h.rename(&title)? }))
            }
            Method::SessionFork => {
                let id = required_str(&params, "id")?;
                let at = params.get("at").and_then(|v| v.as_u64());
                let h = self.harness.fork_session(&id, at)?;
                Ok(json!({ "meta": h.meta() }))
            }
            Method::SessionExport => {
                let id = required_str(&params, "id")?;
                Ok(json!({ "document": self.harness.export_session(&id)? }))
            }
            Method::SessionImport => {
                let doc = params
                    .get("document")
                    .cloned()
                    .ok_or_else(|| SdkError::config("missing 'document'"))?;
                Ok(json!({ "meta": self.harness.import_session(&doc)? }))
            }
            Method::SessionUndo => {
                let id = required_str(&params, "id")?;
                let h = self.harness.get_session(&id)?;
                Ok(json!({ "seq": h.undo()? }))
            }
            Method::SessionDelete => {
                let id = required_str(&params, "id")?;
                self.harness.delete_session(&id)?;
                Ok(json!({ "deleted": id }))
            }
            Method::SessionEvent => {
                let id = required_str(&params, "id")?;
                let h = self.harness.get_session(&id)?;
                let event = h.append_event(
                    params
                        .get("kind")
                        .and_then(|v| v.as_str())
                        .unwrap_or("note"),
                    params.get("payload").cloned().unwrap_or(json!({})),
                )?;
                Ok(json!({ "event": event }))
            }
            Method::EventsAfter => {
                let id = required_str(&params, "id")?;
                let after = params.get("after").and_then(|v| v.as_u64()).unwrap_or(0);
                let kinds: Vec<String> = params
                    .get("kinds")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                let h = self.harness.get_session(&id)?;
                let events = h.events_after(after, &crate::events::EventFilter { kinds })?;
                Ok(json!({ "events": events }))
            }
            Method::SessionSetModel => {
                let id = required_str(&params, "id")?;
                let h = self.harness.get_session(&id)?;
                let ev = h.set_model(
                    params
                        .get("provider")
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                    params.get("model").and_then(|v| v.as_str()).unwrap_or(""),
                    params
                        .get("effort")
                        .and_then(|v| v.as_str())
                        .unwrap_or("medium"),
                )?;
                Ok(json!({ "event": ev }))
            }
            Method::SessionSetPermission => {
                let id = required_str(&params, "id")?;
                let h = self.harness.get_session(&id)?;
                let ev = h.set_permission(
                    params
                        .get("mode")
                        .and_then(|v| v.as_str())
                        .unwrap_or("auto"),
                )?;
                Ok(json!({ "event": ev }))
            }
            Method::SessionCompact => {
                let id = required_str(&params, "id")?;
                let h = self.harness.get_session(&id)?;
                Ok(json!({ "event": h.compact()? }))
            }
            Method::SessionPrompt => {
                let id = required_str(&params, "id")?;
                let text = required_str(&params, "text")?;
                let h = self.harness.get_session(&id)?;
                Ok(json!({ "turn": h.prompt(&text)? }))
            }
            Method::SessionSteer => {
                let id = required_str(&params, "id")?;
                let text = required_str(&params, "text")?;
                let h = self.harness.get_session(&id)?;
                Ok(json!({ "event": h.steer(&text)? }))
            }
            Method::SessionCancel => {
                let id = required_str(&params, "id")?;
                let h = self.harness.get_session(&id)?;
                Ok(json!({ "event": h.cancel()? }))
            }
            Method::ApprovalRespond => {
                let resp: ApprovalResponse = serde_json::from_value(params.clone())
                    .map_err(|e| SdkError::config(e.to_string()))?;
                Ok(json!({ "accepted": true, "decision": resp.decision }))
            }
            Method::ToolsList => Ok(json!({ "tools": self.harness.tools_catalog() })),
            Method::SkillsList => {
                let cwd = params
                    .get("cwd")
                    .and_then(|v| v.as_str())
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| self.harness.home().to_path_buf());
                let cat = self.harness.skills_catalog(&cwd)?;
                let summaries: Vec<omnicode_skills::catalog::SkillSummary> =
                    cat.list().iter().map(Into::into).collect();
                Ok(json!({ "skills": summaries }))
            }
            Method::SkillActivate => {
                let cwd = params
                    .get("cwd")
                    .and_then(|v| v.as_str())
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| self.harness.home().to_path_buf());
                let name = required_str(&params, "name")?;
                let args = params.get("args").and_then(|v| v.as_str()).unwrap_or("");
                let trigger = params
                    .get("trigger")
                    .and_then(|v| v.as_str())
                    .unwrap_or("model-tool");
                let cat = self.harness.skills_catalog(&cwd)?;
                match cat.try_activate(&name, args, trigger) {
                    Ok(act) => Ok(json!({ "activation": act.record, "text": act.block })),
                    Err(omnicode_skills::ActivateError::NotFound(_)) => {
                        Err(SdkError::config(format!("unknown skill '{name}'"))
                            .with_code("skill_not_found"))
                    }
                    Err(omnicode_skills::ActivateError::ModelInvocationDisabled(_)) => Err(
                        SdkError::config(format!(
                            "skill '{name}' can only be triggered by the user (model invocation is disabled)"
                        ))
                        .with_code("skill_invocation_disabled"),
                    ),
                }
            }
        }
    }

    /// All methods advertised.
    pub fn methods() -> Vec<&'static str> {
        ALL.iter().map(|m| m.as_str()).collect()
    }
}

impl SdkError {
    pub(crate) fn with_code(mut self, code: &str) -> Self {
        self.code = code.to_string();
        self
    }
}

fn required_str(params: &Value, key: &str) -> Result<String, SdkError> {
    params
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| SdkError::config(format!("missing '{key}'")))
}

/// Stdio JSON-RPC channel: line-delimited requests on stdin, responses on stdout.
pub struct StdioChannel {
    reader: tokio::io::BufReader<tokio::io::Stdin>,
    writer: tokio::io::Stdout,
}

impl Default for StdioChannel {
    fn default() -> Self {
        Self::new()
    }
}

impl StdioChannel {
    pub fn new() -> Self {
        Self {
            reader: tokio::io::BufReader::new(tokio::io::stdin()),
            writer: tokio::io::stdout(),
        }
    }
}

#[async_trait]
impl Channel for StdioChannel {
    async fn call(&self, _method: &str, _params: Value) -> Result<Value, SdkError> {
        Err(SdkError::config(
            "StdioChannel is a server-side stream; use serve_stdio() for request/response",
        ))
    }
}

impl StdioChannel {
    /// Serve requests from stdin until EOF (used by `omnicode sdk serve`).
    pub async fn serve_stdio(&mut self, dispatcher: Arc<Dispatcher>) -> std::io::Result<()> {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
        let mut line = String::new();
        loop {
            line.clear();
            let n = self.reader.read_line(&mut line).await?;
            if n == 0 {
                break;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let response = match serde_json::from_str::<RpcRequest>(trimmed) {
                Ok(req) => dispatcher.handle_frame(&req).await,
                Err(e) => RpcResponse::err(Value::Null, codes::PARSE_ERROR, e.to_string(), None),
            };
            let mut out = serde_json::to_string(&response).unwrap_or_else(|_| "{}".into());
            out.push('\n');
            self.writer.write_all(out.as_bytes()).await?;
            self.writer.flush().await?;
        }
        Ok(())
    }
}
