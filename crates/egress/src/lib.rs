//! OmniCode egress broker: the only place the core makes outbound HTTP requests.
//!
//! - `policy`: URL/SSRF validation (https only, private-network block, redirect re-check).
//! - `client`: `EgressClient` — JSON POST/GET and SSE streams over rustls (no OpenSSL).
//! - `sse`: incremental Server-Sent Events decoder shared by every streaming provider.
//! - `creds`: local credential store (`<home>/credentials.json`, mode 0600).

pub mod client;
pub mod creds;
mod http_stream;
pub mod policy;
pub mod sse;
pub mod sse_stream;

pub use client::{EgressClient, HttpResponse, header_name, header_value, headers, with_bearer};
pub use creds::{CredentialStore, redact_keys, resolve_api_key, resolve_api_keys};
pub use http_stream::{HttpStreamBody, HttpStreamResponse};
pub use policy::{EgressError, EgressPolicy, is_private_ip, set_header};
pub use reqwest::Url;
pub use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
pub use sse::{SseDecoder, SseEvent};
pub use sse_stream::SseStream;
