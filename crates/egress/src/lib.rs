//! OmniCode egress broker: the only place the core makes outbound HTTP requests.
//!
//! - `policy`: URL/SSRF validation (https only, private-network block, redirect re-check).
//! - `client`: `EgressClient` — JSON POST/GET and SSE streams over rustls (no OpenSSL).
//! - `sse`: incremental Server-Sent Events decoder shared by every streaming provider.
//! - `creds`: local credential store (`<home>/credentials.json`, mode 0600).

pub mod broker;
mod broker_http;
mod broker_request;
mod broker_server;
pub mod client;
pub mod creds;
pub mod dns;
mod http_stream;
pub mod policy;
pub mod sse;
pub mod sse_stream;

pub use broker::{
    BrokerConfig, BrokerCredential, child_env_with_proxy, host_allowed,
    host_restriction_denial_copy,
};
pub use broker_server::RunningBroker;
pub use client::{EgressClient, HttpResponse, header_name, header_value, headers, with_bearer};
pub use creds::{CredentialStore, redact_keys, resolve_api_key, resolve_api_keys};
pub use dns::{DnsPinner, HostResolver, SystemResolver, normalize_host};
pub use http_stream::{HttpStreamBody, HttpStreamResponse};
pub use policy::{EgressError, EgressPolicy, is_private_ip, set_header};
pub use reqwest::Url;
pub use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
pub use sse::{SseDecoder, SseEvent};
pub use sse_stream::SseStream;
