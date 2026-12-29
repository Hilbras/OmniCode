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
pub mod catalog;
pub mod error;
pub mod google;
pub mod models;
pub mod openai;
pub mod openai_responses;
pub mod presets;
pub mod types;
pub mod urls;

pub use adapter::{Provider, ProviderConfig};
pub use auxiliary::{
    AuxRouteKind, AuxRouteOverride, AuxTask, ResolvedAuxRoute, resolve_aux_route, route_is_pinned,
};
pub use error::{ModelCallFailure, ProviderError, RetryClass};
pub use presets::{PRESETS, ProviderPreset, infer_wire, preset};
pub use types::{
    AuthStyle, Block, Message, MessageOrigin, ModelRequest, ModelResponse, Role, StopReason,
    StreamEvent, ToolCallOut, ToolChoice, ToolSpec, Usage, Wire, canonical_tool_specs,
};
pub use urls::{BaseUrlCheck, derive_provider_id, parse_base_url};
