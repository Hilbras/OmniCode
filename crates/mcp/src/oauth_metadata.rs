//! OAuth metadata discovery, dynamic client registration and endpoint
//! admission for remote MCP servers (spec 0030b).

use std::time::Duration;

use omnicode_egress::{EgressClient, EgressPolicy, headers};
use serde_json::{Value, json};

use crate::oauth::canonical_server_key;
use crate::policy::endpoint_policy;
use crate::protocol::McpError;
use crate::transport_http::map_egress;

const DISCOVERY_TIMEOUT_MS: u64 = 15_000;
const REGISTRATION_TIMEOUT_MS: u64 = 30_000;
const TOKEN_TIMEOUT_MS: u64 = 30_000;

/// Discovered OAuth resource + authorization server metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthMetadata {
    pub resource: String,
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: Option<String>,
    pub revocation_endpoint: Option<String>,
}

/// Dynamic client registration result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthRegistration {
    pub client_id: String,
    pub client_secret: Option<String>,
    pub redirect_uri: String,
}

/// Admit one OAuth-related URL (scheme/host/private-network/credentials).
pub fn admit_url(url: &str, allow_private_network: bool) -> crate::Result<()> {
    let parsed = omnicode_egress::Url::parse(url.trim())
        .map_err(|error| McpError::Policy(format!("invalid url: {error}")))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(McpError::Policy(format!(
            "url must not embed credentials: {url}"
        )));
    }
    endpoint_policy(url, allow_private_network).map_err(|error| McpError::Policy(error.to_string()))
}

/// Egress client honoring `allow_private_network`.
pub(crate) fn oauth_client(allow_private_network: bool) -> crate::Result<EgressClient> {
    let policy = if allow_private_network {
        EgressPolicy::local()
    } else {
        EgressPolicy::strict()
    };
    EgressClient::new(policy).map_err(map_egress)
}

fn json_headers() -> crate::Result<omnicode_egress::HeaderMap> {
    headers(&[("accept", "application/json")]).map_err(map_egress)
}

fn excerpt(text: &str) -> String {
    text.chars().take(300).collect()
}

fn string_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

async fn try_get_json(
    client: &EgressClient,
    url: &str,
    allow_private_network: bool,
) -> crate::Result<Option<Value>> {
    admit_url(url, allow_private_network)?;
    let headers = json_headers()?;
    let response = tokio::time::timeout(
        Duration::from_millis(DISCOVERY_TIMEOUT_MS),
        client.get_json(url, &headers),
    )
    .await
    .map_err(|_| McpError::Timeout(DISCOVERY_TIMEOUT_MS))?
    .map_err(map_egress)?;
    match response.status {
        200..=299 => Ok(Some(response.json().map_err(|error| {
            McpError::OAuth(format!("invalid metadata JSON from {url}: {error}"))
        })?)),
        404 => Ok(None),
        status => Err(McpError::Http(format!(
            "GET {url} returned HTTP {status}: {}",
            excerpt(&response.body)
        ))),
    }
}

fn parse_metadata_endpoints(
    value: &Value,
    resource: String,
    issuer: String,
    fallback: Option<&OAuthMetadata>,
) -> crate::Result<OAuthMetadata> {
    let authorization_endpoint = string_field(value, "authorization_endpoint")
        .map(str::to_string)
        .or_else(|| fallback.map(|meta| meta.authorization_endpoint.clone()))
        .ok_or_else(|| {
            McpError::OAuth("authorization server metadata missing authorization_endpoint".into())
        })?;
    let token_endpoint = string_field(value, "token_endpoint")
        .map(str::to_string)
        .or_else(|| fallback.map(|meta| meta.token_endpoint.clone()))
        .ok_or_else(|| {
            McpError::OAuth("authorization server metadata missing token_endpoint".into())
        })?;
    let registration_endpoint = string_field(value, "registration_endpoint")
        .map(str::to_string)
        .or_else(|| fallback.and_then(|meta| meta.registration_endpoint.clone()));
    let revocation_endpoint = string_field(value, "revocation_endpoint")
        .map(str::to_string)
        .or_else(|| fallback.and_then(|meta| meta.revocation_endpoint.clone()));
    Ok(OAuthMetadata {
        resource,
        issuer,
        authorization_endpoint,
        token_endpoint,
        registration_endpoint,
        revocation_endpoint,
    })
}

fn admit_metadata_urls(metadata: &OAuthMetadata, allow_private_network: bool) -> crate::Result<()> {
    admit_url(&metadata.authorization_endpoint, allow_private_network)?;
    admit_url(&metadata.token_endpoint, allow_private_network)?;
    if let Some(url) = &metadata.registration_endpoint {
        admit_url(url, allow_private_network)?;
    }
    if let Some(url) = &metadata.revocation_endpoint {
        admit_url(url, allow_private_network)?;
    }
    Ok(())
}

/// Protected-resource (RFC 9728) → authorization-server (RFC 8414) discovery.
pub async fn discover_metadata(
    server_url: &str,
    allow_private_network: bool,
) -> crate::Result<OAuthMetadata> {
    admit_url(server_url, allow_private_network)?;
    let server = omnicode_egress::Url::parse(server_url.trim())
        .map_err(|error| McpError::OAuth(format!("invalid server URL: {error}")))?;
    let canonical_resource = canonical_server_key(server_url)?;
    let origin = server.origin().ascii_serialization();
    let path = server.path();
    let mut resource_urls = Vec::new();
    if !path.is_empty() && path != "/" {
        resource_urls.push(format!(
            "{origin}/.well-known/oauth-protected-resource{}",
            path.trim_end_matches('/')
        ));
    }
    resource_urls.push(format!("{origin}/.well-known/oauth-protected-resource"));
    let client = oauth_client(allow_private_network)?;
    let mut resource_meta: Option<Value> = None;
    for url in &resource_urls {
        if let Some(value) = try_get_json(&client, url, allow_private_network).await? {
            resource_meta = Some(value);
            break;
        }
    }
    let Some(resource_meta) = resource_meta else {
        return Err(McpError::OAuth(format!(
            "protected resource metadata not found for {server_url}"
        )));
    };
    let resource = string_field(&resource_meta, "resource")
        .map(str::to_string)
        .unwrap_or(canonical_resource);
    // Some test gateways expose authorization-server fields directly.
    if let Some(issuer) = string_field(&resource_meta, "authorization_server") {
        let metadata =
            parse_metadata_endpoints(&resource_meta, resource, issuer.to_string(), None)?;
        admit_metadata_urls(&metadata, allow_private_network)?;
        return Ok(metadata);
    }
    let auth_server = resource_meta
        .get("authorization_servers")
        .and_then(Value::as_array)
        .and_then(|servers| servers.iter().find_map(Value::as_str))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            McpError::OAuth("protected resource metadata missing authorization_servers".into())
        })?;
    admit_url(auth_server, allow_private_network)?;
    let issuer = auth_server.trim_end_matches('/').to_string();
    let as_urls = [
        format!("{issuer}/.well-known/oauth-authorization-server"),
        format!("{issuer}/.well-known/openid-configuration"),
    ];
    let mut as_meta: Option<Value> = None;
    for url in &as_urls {
        if let Some(value) = try_get_json(&client, url, allow_private_network).await? {
            as_meta = Some(value);
            break;
        }
    }
    let Some(as_meta) = as_meta else {
        return Err(McpError::OAuth(format!(
            "authorization server metadata not found for {auth_server}"
        )));
    };
    let declared_issuer = string_field(&as_meta, "issuer")
        .map(|value| value.trim_end_matches('/').to_string())
        .unwrap_or(issuer);
    let metadata = parse_metadata_endpoints(&as_meta, resource, declared_issuer, None)?;
    admit_metadata_urls(&metadata, allow_private_network)?;
    Ok(metadata)
}

/// Perform OAuth dynamic client registration (public client, PKCE).
pub async fn register_client(
    metadata: &OAuthMetadata,
    redirect_uri: &str,
    allow_private_network: bool,
    client_name: &str,
) -> crate::Result<OAuthRegistration> {
    let endpoint = metadata.registration_endpoint.as_deref().ok_or_else(|| {
        McpError::OAuth("authorization server does not advertise registration_endpoint".into())
    })?;
    admit_url(endpoint, allow_private_network)?;
    let client = oauth_client(allow_private_network)?;
    let headers = json_headers()?;
    let body = json!({
        "client_name": client_name,
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    let response = tokio::time::timeout(
        Duration::from_millis(REGISTRATION_TIMEOUT_MS),
        client.post_json(endpoint, &headers, &body),
    )
    .await
    .map_err(|_| McpError::Timeout(REGISTRATION_TIMEOUT_MS))?
    .map_err(map_egress)?;
    if !(200..300).contains(&response.status) {
        return Err(McpError::Http(format!(
            "client registration at {endpoint} returned HTTP {}: {}",
            response.status,
            excerpt(&response.body)
        )));
    }
    let value: Value = response
        .json()
        .map_err(|error| McpError::OAuth(format!("invalid registration response JSON: {error}")))?;
    let client_id = string_field(&value, "client_id")
        .ok_or_else(|| McpError::OAuth("registration response missing client_id".into()))?
        .to_string();
    let client_secret = string_field(&value, "client_secret").map(str::to_string);
    Ok(OAuthRegistration {
        client_id,
        client_secret,
        redirect_uri: redirect_uri.to_string(),
    })
}

/// POST an `application/x-www-form-urlencoded` OAuth request and decode the
/// JSON response, mapping OAuth error payloads to typed errors.
pub(crate) async fn post_form_json(
    url: &str,
    allow_private_network: bool,
    form: &[(&str, &str)],
    context: &str,
) -> crate::Result<Value> {
    admit_url(url, allow_private_network)?;
    let client = oauth_client(allow_private_network)?;
    let headers = json_headers()?;
    let response = tokio::time::timeout(
        Duration::from_millis(TOKEN_TIMEOUT_MS),
        client.post_form(url, &headers, form),
    )
    .await
    .map_err(|_| McpError::Timeout(TOKEN_TIMEOUT_MS))?
    .map_err(map_egress)?;
    let value: Value = serde_json::from_str(&response.body).unwrap_or(Value::Null);
    if !(200..300).contains(&response.status) {
        let detail = string_field(&value, "error_description")
            .or_else(|| string_field(&value, "error"))
            .map(str::to_string)
            .unwrap_or_else(|| excerpt(&response.body));
        return Err(McpError::OAuth(format!(
            "{context} failed (HTTP {}): {detail}",
            response.status
        )));
    }
    if value.is_null() {
        return Err(McpError::OAuth(format!(
            "{context} returned an invalid JSON body"
        )));
    }
    Ok(value)
}

/// Build the authorization URL for a PKCE authorization-code flow.
pub fn build_authorization_url(
    metadata: &OAuthMetadata,
    registration: &OAuthRegistration,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> crate::Result<String> {
    let mut url = omnicode_egress::Url::parse(&metadata.authorization_endpoint)
        .map_err(|error| McpError::OAuth(format!("invalid authorization_endpoint: {error}")))?;
    {
        let mut query = url.query_pairs_mut();
        query
            .append_pair("response_type", "code")
            .append_pair("client_id", &registration.client_id)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("state", state)
            .append_pair("code_challenge", code_challenge)
            .append_pair("code_challenge_method", "S256");
        if !metadata.resource.is_empty() {
            query.append_pair("resource", &metadata.resource);
        }
    }
    Ok(url.to_string())
}
