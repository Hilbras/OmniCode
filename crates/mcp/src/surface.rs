//! Typed resources/prompts result decoding (spec 0030c). The raw methods on
//! [`McpClient`] remain available; these verify the expected MCP result shapes
//! and surface typed protocol errors on malformed payloads.

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::client::McpClient;
use crate::protocol::{
    McpError, PromptGetResult, PromptListResult, ResourceListResult, ResourceReadResult,
};

fn decode<T: DeserializeOwned>(method: &str, value: Value) -> crate::Result<T> {
    serde_json::from_value(value)
        .map_err(|error| McpError::Protocol(format!("invalid {method} result: {error}")))
}

impl McpClient {
    /// `resources/list` decoded into the verified result shape.
    pub async fn list_resources_typed(&self) -> crate::Result<ResourceListResult> {
        let value = self.list_resources().await?;
        decode("resources/list", value)
    }

    /// `resources/read` decoded into the verified result shape.
    pub async fn read_resource_typed(&self, uri: &str) -> crate::Result<ResourceReadResult> {
        let value = self.read_resource(uri).await?;
        decode("resources/read", value)
    }

    /// `prompts/list` decoded into the verified result shape.
    pub async fn list_prompts_typed(&self) -> crate::Result<PromptListResult> {
        let value = self.list_prompts().await?;
        decode("prompts/list", value)
    }

    /// `prompts/get` decoded into the verified result shape.
    pub async fn get_prompt_typed(
        &self,
        name: &str,
        args: Value,
    ) -> crate::Result<PromptGetResult> {
        let value = self.get_prompt(name, args).await?;
        decode("prompts/get", value)
    }
}

/// Validate an elicitation request shape from a server (`message` non-empty).
pub fn validate_elicitation_request(params: &Value) -> Result<String, String> {
    let message = params
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .ok_or_else(|| "elicitation request missing message".to_string())?;
    Ok(message.to_string())
}
