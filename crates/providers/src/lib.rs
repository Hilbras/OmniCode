//! OmniCode provider adapters over the egress broker.
//!
//! Canonical types (`types`), provider presets + wire inference (`presets`),
//! auth/config (`adapter::ProviderConfig`), and one streaming adapter per wire:
//! OpenAI Chat Completions / Responses, Anthropic Messages, Google GenAI.

pub mod adapter;
pub mod anthropic;
pub mod anthropic_body;
pub mod auxiliary;
pub mod cache_plan;
pub mod capabilities;
pub mod catalog;
pub mod credential_pool;
pub mod custom_headers;
pub mod error;
pub mod fallback;
pub mod google;
pub mod health;
pub mod model_info;
pub mod models;
pub mod openai;
pub mod openai_responses;
mod pool_policy;
pub mod presets;
pub mod reasoning;
mod stream_pool;
pub mod types;
pub mod urls;
pub mod vertex;
pub mod watchdog;

pub use adapter::{Provider, ProviderConfig};
pub use auxiliary::{
    AuxRouteKind, AuxRouteOverride, AuxTask, ResolvedAuxRoute, resolve_aux_route, route_is_pinned,
};
pub use capabilities::{ModelCapability, model_capability};
pub use credential_pool::{
    CredentialPool, KeySnapshot, PoolKey, PoolPolicy, PoolSnapshot, Selection, global_pool,
    scope_key,
};
pub use custom_headers::{CUSTOM_HEADERS_ENV, env_custom_headers, parse_custom_headers};
pub use error::{ModelCallFailure, ProviderError, RetryClass};
pub use fallback::{CandidateFailure, FallbackEntry, FallbackExhausted, FallbackPlan};
pub use health::{HealthProbe, HealthSnapshot, HealthTracker};
pub use model_info::{
    ModelCatalogEntry, ModelInfo, ModelOverrides, resolve_model_info, thinking_model,
};
pub use presets::{PRESETS, ProviderPreset, infer_wire, preset};
pub use types::{
    AuthStyle, Block, CompactionItemOut, Message, MessageOrigin, ModelRequest, ModelResponse, Role,
    StopReason, StreamEvent, ToolCallOut, ToolChoice, ToolSpec, Usage, Wire, canonical_tool_specs,
};
pub use urls::{BaseUrlCheck, derive_provider_id, parse_base_url};
