//! Prompt-cache planning: Anthropic-style `cache_control` breakpoints.
//!
//! A plan is pure data derived from a [`ModelRequest`], the wire protocol and
//! route. Adapters decide *how* to encode it; other wires ignore plans.
//! Anthropic allows at most 4 breakpoints per request:
//! - with a static system prefix: 2 system blocks + last 2 messages;
//! - system without static prefix: 1 system block + last 3 messages;
//! - no system prompt: last 4 messages.
//!
//! One-shot requests (no tools, at most one user message, no assistant/tool
//! messages) skip markers entirely: caching would only add write cost.

use crate::types::{Block, Message, ModelRequest, Role, Wire};

/// Shared prompt-cache lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CacheTtl {
    #[default]
    FiveMinutes,
    OneHour,
}

impl CacheTtl {
    /// Wire value used in `cache_control.ttl`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FiveMinutes => "5m",
            Self::OneHour => "1h",
        }
    }

    /// Parse `5m`/`5min`/`300s`/empty or `1h`/`60m`/`3600s`.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "5m" | "5min" | "300" | "300s" => Some(Self::FiveMinutes),
            "1h" | "60m" | "3600" | "3600s" | "one_hour" | "long" => Some(Self::OneHour),
            _ => None,
        }
    }
}

/// Environment knobs for prompt caching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachePlanOptions {
    /// Master switch (default on; disabled silently on unsupported wires).
    pub enabled: bool,
    /// Shared TTL applied to every breakpoint.
    pub ttl: CacheTtl,
}

impl Default for CachePlanOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            ttl: CacheTtl::FiveMinutes,
        }
    }
}

impl CachePlanOptions {
    /// Disabled options with the default TTL.
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            ttl: CacheTtl::FiveMinutes,
        }
    }

    /// Read `OMNICODE_PROMPT_CACHE` (`off`/`0`/`false`/`no` disables) and
    /// `OMNICODE_PROMPT_CACHE_TTL` (`5m` or `1h`). Invalid values fall back to
    /// defaults.
    pub fn from_env() -> Self {
        let mut options = Self::default();
        if let Ok(raw) = std::env::var("OMNICODE_PROMPT_CACHE") {
            let value = raw.trim().to_ascii_lowercase();
            match value.as_str() {
                "off" | "0" | "false" | "no" | "disabled" => options.enabled = false,
                "on" | "1" | "true" | "yes" | "enabled" => options.enabled = true,
                _ => {}
            }
        }
        if let Ok(raw) = std::env::var("OMNICODE_PROMPT_CACHE_TTL")
            && let Some(ttl) = CacheTtl::parse(&raw)
        {
            options.ttl = ttl;
        }
        options
    }
}

/// Breakpoint layout for the system prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemPlan {
    /// Emit a breakpoint at the end of the static prefix (before the
    /// environment/context tail) as well as at the end of the system prompt.
    pub static_prefix: bool,
    /// Emit a breakpoint at the end of the system prompt.
    pub end: bool,
}

/// An Anthropic-style prompt-cache plan for one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachePlan {
    /// Whether markers may be emitted at all.
    pub enabled: bool,
    /// Shared TTL for all breakpoints.
    pub ttl: CacheTtl,
    /// System breakpoint layout; `None` when there is no non-empty system prompt.
    pub system: Option<SystemPlan>,
    /// Canonical *request* message indices (ascending) carrying a breakpoint.
    pub message_breakpoints: Vec<usize>,
    /// Whether `role: tool` / `tool_result` parts may carry markers. Disabled
    /// for LiteLLM-style routes that strip or reject them.
    pub mark_tool_results: bool,
}

impl CachePlan {
    /// An inactive plan that emits no markers.
    pub fn disabled(ttl: CacheTtl) -> Self {
        Self {
            enabled: false,
            ttl,
            system: None,
            message_breakpoints: Vec::new(),
            mark_tool_results: true,
        }
    }

    /// True when at least one marker will actually be emitted.
    pub fn is_active(&self) -> bool {
        self.enabled && (self.system.is_some() || !self.message_breakpoints.is_empty())
    }
}

/// Per-wire capability flag: only Anthropic Messages understands
/// `cache_control` blocks today. Other wires keep their request bodies
/// unchanged.
pub fn supports_cache_control(wire: Wire) -> bool {
    matches!(wire, Wire::Anthropic)
}

/// One-shot request detector: no tools, at most one user message, and no
/// assistant or tool messages. Markers would only pay cache-write cost.
pub fn is_one_shot(request: &ModelRequest) -> bool {
    if !request.tools.is_empty() {
        return false;
    }
    let mut users = 0usize;
    for message in &request.messages {
        match message.role {
            Role::User => users += 1,
            Role::Assistant | Role::Tool | Role::System => return false,
        }
    }
    users <= 1
}

/// Heuristic for LiteLLM-style proxy routes, where `role: tool` part markers
/// are omitted (the proxy can drop or reject per-part `cache_control`).
pub fn is_litellm_route(base_url: &str) -> bool {
    let lower = base_url.to_ascii_lowercase();
    lower.contains("litellm") || lower.contains(":4000")
}

/// Split a system prompt at the environment/context tail marker
/// (`\n\n# Environment`). Returns `(static_prefix, dynamic_tail)` that
/// concatenate exactly to the original string. `None` when the marker is
/// absent or the prefix would be blank.
pub fn split_system_prefix(system: &str) -> Option<(&str, &str)> {
    const MARKER: &str = "\n\n# Environment";
    let idx = system.find(MARKER)?;
    let prefix = &system[..idx + 2];
    if prefix.trim().is_empty() {
        return None;
    }
    Some((prefix, &system[idx + 2..]))
}

/// True when a message renders non-empty content and may carry a breakpoint.
fn is_eligible(message: &Message, mark_tool_results: bool) -> bool {
    match message.role {
        Role::Assistant => message.blocks.iter().any(|b| match b {
            Block::Text { text } | Block::Thinking { text, .. } => !text.is_empty(),
            Block::ToolCall { .. } => true,
            Block::ToolResult { .. } | Block::Compaction { .. } => false,
        }),
        Role::User | Role::Tool | Role::System => message.blocks.iter().any(|b| match b {
            Block::Text { text } => !text.is_empty(),
            Block::ToolResult { .. } => mark_tool_results,
            _ => false,
        }),
    }
}

/// Plan prompt-cache breakpoints for one request.
pub fn plan_for(
    request: &ModelRequest,
    wire: Wire,
    base_url: &str,
    options: CachePlanOptions,
) -> CachePlan {
    if !options.enabled || !supports_cache_control(wire) || is_one_shot(request) {
        return CachePlan::disabled(options.ttl);
    }
    let mark_tool_results = !is_litellm_route(base_url);
    let system_text = request
        .system
        .as_deref()
        .filter(|text| !text.trim().is_empty());
    let has_static_prefix = system_text.and_then(split_system_prefix).is_some();
    let system = system_text.map(|_| SystemPlan {
        static_prefix: has_static_prefix,
        end: true,
    });
    let limit = if has_static_prefix {
        2
    } else if system_text.is_some() {
        3
    } else {
        4
    };
    let mut breakpoints: Vec<usize> = request
        .messages
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, message)| is_eligible(message, mark_tool_results))
        .map(|(index, _)| index)
        .take(limit)
        .collect();
    breakpoints.sort_unstable();
    CachePlan {
        enabled: true,
        ttl: options.ttl,
        system,
        message_breakpoints: breakpoints,
        mark_tool_results,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ttl_parsing() {
        assert_eq!(CacheTtl::parse("5m"), Some(CacheTtl::FiveMinutes));
        assert_eq!(CacheTtl::parse("1h"), Some(CacheTtl::OneHour));
        assert_eq!(CacheTtl::parse("bogus"), None);
        assert_eq!(CacheTtl::OneHour.as_str(), "1h");
    }

    #[test]
    fn system_prefix_split_is_lossless() {
        let text = "identity\n\n# Environment\nos: linux";
        let (prefix, tail) = split_system_prefix(text).unwrap();
        assert_eq!(format!("{prefix}{tail}"), text);
        assert_eq!(prefix, "identity\n\n");
        assert_eq!(tail, "# Environment\nos: linux");
        assert!(split_system_prefix("no marker").is_none());
        assert!(split_system_prefix("\n\n# Environment\nos: linux").is_none());
    }
}
