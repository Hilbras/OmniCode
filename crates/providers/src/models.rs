//! `/models` discovery dispatch across wires.

use crate::adapter::Provider;
use crate::error::ProviderError;
use crate::types::Wire;

/// List model ids from the provider's model listing route.
pub async fn list_models(provider: &Provider) -> Result<Vec<String>, ProviderError> {
    match provider.config.wire {
        Wire::Anthropic => crate::anthropic::list_models(provider).await,
        Wire::GoogleGenAi => crate::google::list_models(provider).await,
        Wire::VertexAi => crate::vertex::list_models(provider).await,
        Wire::OpenAiChat | Wire::OpenAiResponses => crate::openai::list_models(provider).await,
    }
}
