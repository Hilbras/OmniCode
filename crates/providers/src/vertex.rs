//! Google Vertex AI adapter (Gemini publisher route on `aiplatform`).
//!
//! Request shape and SSE parsing are shared with Google GenAI; only the URL
//! construction (`/v1/projects/{project}/locations/{location}/publishers/
//! google/models/{model}:streamGenerateContent?alt=sse`) and project/location
//! resolution differ. Project/location come from `GOOGLE_CLOUD_PROJECT` /
//! `GOOGLE_CLOUD_LOCATION` (or `VERTEX_PROJECT`/`VERTEX_LOCATION`), with the
//! location inferred from `{location}-aiplatform.googleapis.com` when absent.

use serde_json::Value;

use crate::adapter::{Provider, join_url};
use crate::error::ProviderError;
use crate::types::{ModelRequest, StreamEvent, Usage};

fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Location encoded in a regional Vertex host, e.g.
/// `us-central1-aiplatform.googleapis.com` → `us-central1`.
pub fn location_from_base_url(base_url: &str) -> Option<String> {
    let host = base_url
        .split("://")
        .nth(1)
        .unwrap_or(base_url)
        .split('/')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");
    let host = host.to_ascii_lowercase();
    let prefix = host.strip_suffix("-aiplatform.googleapis.com")?;
    (!prefix.is_empty()).then(|| prefix.to_string())
}

/// Resolve `(project, location)` for Vertex requests.
pub fn vertex_coordinates(base_url: &str) -> Result<(String, String), ProviderError> {
    let project = env_nonempty("GOOGLE_CLOUD_PROJECT")
        .or_else(|| env_nonempty("VERTEX_PROJECT"))
        .ok_or_else(|| {
            ProviderError::Config(
                "Vertex AI requires GOOGLE_CLOUD_PROJECT (or VERTEX_PROJECT)".into(),
            )
        })?;
    let location = env_nonempty("GOOGLE_CLOUD_LOCATION")
        .or_else(|| env_nonempty("VERTEX_LOCATION"))
        .or_else(|| location_from_base_url(base_url))
        .unwrap_or_else(|| "us-central1".to_string());
    Ok((project, location))
}

fn normalize_model(model: &str) -> &str {
    model
        .trim()
        .trim_start_matches("publishers/google/models/")
        .trim_start_matches("models/")
}

fn api_root(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.ends_with("/v1") || base.ends_with("/v1beta") {
        base.to_string()
    } else {
        format!("{base}/v1")
    }
}

/// Build the Vertex streaming URL for one model.
pub fn stream_url(base_url: &str, model: &str) -> Result<String, ProviderError> {
    let base = base_url.trim_end_matches('/');
    if base.contains(":streamGenerateContent") {
        return Ok(base.to_string());
    }
    let (project, location) = vertex_coordinates(base)?;
    let model = normalize_model(model);
    let root = api_root(base);
    Ok(format!(
        "{root}/projects/{project}/locations/{location}/publishers/google/models/{model}:streamGenerateContent?alt=sse"
    ))
}

/// Stream one request through Vertex AI using the shared Gemini body/SSE path.
pub async fn stream<F>(
    provider: &Provider,
    request: &ModelRequest,
    on_event: &mut F,
) -> Result<Usage, ProviderError>
where
    F: FnMut(StreamEvent),
{
    let url = stream_url(&provider.config.base_url, &request.model)?;
    crate::google::stream_with_url(provider, request, &url, on_event).await
}

/// Vertex `/models` listing (`publishers/google/models`).
pub async fn list_models(provider: &Provider) -> Result<Vec<String>, ProviderError> {
    let base = provider.config.base_url.trim_end_matches('/');
    let url = if base.contains("/publishers/google/models") {
        base.to_string()
    } else {
        let (project, location) = vertex_coordinates(base)?;
        let root = api_root(base);
        join_url(
            &root,
            &format!("projects/{project}/locations/{location}/publishers/google/models"),
        )
    };
    let headers = provider.config.request_headers()?;
    let response = provider.client.get_json(&url, &headers).await?;
    if !response.ok() {
        return Err(ProviderError::Http {
            status: response.status,
            body: response.body.chars().take(800).collect(),
        });
    }
    let value: Value = response
        .json()
        .map_err(|e| ProviderError::Decode(e.to_string()))?;
    let mut out = Vec::new();
    if let Some(models) = value.get("models").and_then(|v| v.as_array()) {
        for m in models {
            if let Some(name) = m.get("name").and_then(|v| v.as_str()) {
                out.push(
                    name.trim_start_matches("publishers/google/models/")
                        .trim_start_matches("models/")
                        .to_string(),
                );
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_location_from_regional_host() {
        assert_eq!(
            location_from_base_url("https://us-central1-aiplatform.googleapis.com"),
            Some("us-central1".into())
        );
        assert_eq!(
            location_from_base_url("https://europe-west4-aiplatform.googleapis.com/v1"),
            Some("europe-west4".into())
        );
        assert_eq!(location_from_base_url("https://example.test"), None);
    }

    #[test]
    fn normalize_and_root_helpers() {
        assert_eq!(
            normalize_model("publishers/google/models/gemini-2.5-pro"),
            "gemini-2.5-pro"
        );
        assert_eq!(normalize_model("models/gemini-2.5-pro"), "gemini-2.5-pro");
        assert_eq!(api_root("https://x.test"), "https://x.test/v1");
        assert_eq!(api_root("https://x.test/v1"), "https://x.test/v1");
    }
}
