//! Built-in provider presets (old TUI parity): wire protocol, endpoint, auth
//! style, env var, console URL, key hint, optional catalog provider.

use crate::types::{AuthStyle, Wire};

/// One builtin provider preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub base_url: &'static str,
    pub wire: Wire,
    pub auth: AuthStyle,
    /// Custom auth header name when `auth == CustomHeader`.
    pub auth_header: Option<&'static str>,
    pub api_key_env: &'static str,
    pub console_url: &'static str,
    /// Expected key prefix hint (advisory; never enforced).
    pub key_hint: Option<&'static str>,
    pub models: &'static [&'static str],
    /// Model id prefixes/globs hidden from the paid list (free-tier entries).
    pub excluded_models: &'static [&'static str],
    /// models.dev-style catalog provider id, when the vendor publishes one.
    pub catalog_provider: Option<&'static str>,
    /// Per-model wire overrides: `(prefix, wire)`, `*` suffix allowed.
    pub protocol_overrides: &'static [(&'static str, Wire)],
}

const CLAUDE_PREFIX: &[(&str, Wire)] = &[("claude-*", Wire::Anthropic)];
const FREE_PATTERNS: &[&str] = &["*-free", "*-contributor-free", "big-pickle"];

/// Builtin vendors supported by the adapters (same order as the old TUI).
pub const PRESETS: &[ProviderPreset] = &[
    ProviderPreset {
        id: "cline",
        label: "Cline",
        description: "One key for Anthropic, OpenAI, Google and more",
        base_url: "https://api.cline.bot/api/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "CLINE_API_KEY",
        console_url: "https://app.cline.bot",
        key_hint: None,
        models: &[],
        excluded_models: &[],
        catalog_provider: None,
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "openrouter",
        label: "OpenRouter",
        description: "One key for 400+ models across many providers",
        base_url: "https://openrouter.ai/api/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "OPENROUTER_API_KEY",
        console_url: "https://openrouter.ai/keys",
        key_hint: None,
        models: &["anthropic/claude-sonnet-4.5", "openai/gpt-5"],
        excluded_models: &[],
        catalog_provider: Some("openrouter"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "opencode-zen",
        label: "OpenCode Zen",
        description: "Curated models tested by the OpenCode team",
        base_url: "https://opencode.ai/zen/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "OPENCODE_API_KEY",
        console_url: "https://opencode.ai/zen",
        key_hint: None,
        models: &[],
        excluded_models: FREE_PATTERNS,
        catalog_provider: Some("opencode"),
        protocol_overrides: CLAUDE_PREFIX,
    },
    ProviderPreset {
        id: "opencode-go",
        label: "OpenCode Go",
        description: "OpenCode Zen models on the Go plan",
        base_url: "https://opencode.ai/zen/go/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "OPENCODE_API_KEY",
        console_url: "https://opencode.ai/zen",
        key_hint: None,
        models: &[],
        excluded_models: FREE_PATTERNS,
        catalog_provider: Some("opencode"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "nvidia",
        label: "NVIDIA",
        description: "NVIDIA-hosted open models, free developer tier",
        base_url: "https://integrate.api.nvidia.com/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "NVIDIA_API_KEY",
        console_url: "https://build.nvidia.com",
        key_hint: Some("nvapi-"),
        models: &[],
        excluded_models: &[],
        catalog_provider: Some("nvidia"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "nara",
        label: "NaraRouter",
        description: "Affordable multi-model gateway",
        base_url: "https://router.bynara.id/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "NARA_API_KEY",
        console_url: "https://router.bynara.id",
        key_hint: Some("sk-nry-"),
        models: &[],
        excluded_models: &[],
        catalog_provider: None,
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "tokenharbor",
        label: "Token Harbor",
        description: "One universal key for many AI providers",
        base_url: "https://tokenharbor.ai/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "TOKENHARBOR_API_KEY",
        console_url: "https://tokenharbor.ai/dashboard/api-keys",
        key_hint: Some("thk_live_"),
        models: &[],
        excluded_models: &[],
        catalog_provider: None,
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "openai",
        label: "OpenAI",
        description: "GPT, o-series and Codex models",
        base_url: "https://api.openai.com/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "OPENAI_API_KEY",
        console_url: "https://platform.openai.com/api-keys",
        key_hint: Some("sk-"),
        models: &["gpt-5", "gpt-5-mini", "o4-mini"],
        excluded_models: &[],
        catalog_provider: Some("openai"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "anthropic",
        label: "Anthropic",
        description: "Claude models",
        base_url: "https://api.anthropic.com",
        wire: Wire::Anthropic,
        auth: AuthStyle::ApiKey,
        auth_header: Some("x-api-key"),
        api_key_env: "ANTHROPIC_API_KEY",
        console_url: "https://console.anthropic.com/settings/keys",
        key_hint: Some("sk-ant-"),
        models: &["claude-sonnet-4-5", "claude-opus-4-5", "claude-haiku-4-5"],
        excluded_models: &[],
        catalog_provider: Some("anthropic"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "gemini",
        label: "Google Gemini",
        description: "Gemini models",
        base_url: "https://generativelanguage.googleapis.com/v1beta",
        wire: Wire::GoogleGenAi,
        auth: AuthStyle::CustomHeader,
        auth_header: Some("x-goog-api-key"),
        api_key_env: "GEMINI_API_KEY",
        console_url: "https://aistudio.google.com/apikey",
        key_hint: Some("AIza"),
        models: &["gemini-2.5-pro", "gemini-2.5-flash"],
        excluded_models: &[],
        catalog_provider: Some("google"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "vertex",
        label: "Google Vertex AI",
        description: "Gemini on Google Cloud Vertex AI",
        base_url: "https://us-central1-aiplatform.googleapis.com",
        wire: Wire::VertexAi,
        auth: AuthStyle::CustomHeader,
        auth_header: Some("x-goog-api-key"),
        api_key_env: "VERTEXAI_API_KEY",
        console_url: "https://console.cloud.google.com/vertex-ai",
        key_hint: None,
        models: &["gemini-2.5-pro", "gemini-2.5-flash"],
        excluded_models: &[],
        catalog_provider: Some("google-vertex"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "grok",
        label: "xAI Grok",
        description: "Grok models",
        base_url: "https://api.x.ai/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "XAI_API_KEY",
        console_url: "https://console.x.ai",
        key_hint: Some("xai-"),
        models: &["grok-4", "grok-code-fast-1"],
        excluded_models: &[],
        catalog_provider: Some("xai"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "groq",
        label: "Groq",
        description: "Fast open models on Groq hardware",
        base_url: "https://api.groq.com/openai/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "GROQ_API_KEY",
        console_url: "https://console.groq.com/keys",
        key_hint: Some("gsk_"),
        models: &["llama-3.3-70b-versatile"],
        excluded_models: &[],
        catalog_provider: Some("groq"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "qwen",
        label: "Qwen",
        description: "Alibaba Qwen models",
        base_url: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "DASHSCOPE_API_KEY",
        console_url: "https://bailian.console.alibabacloud.com/",
        key_hint: Some("sk-"),
        models: &["qwen3-coder-plus", "qwen3-max"],
        excluded_models: &[],
        catalog_provider: Some("alibaba"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "minimax",
        label: "MiniMax",
        description: "MiniMax models",
        base_url: "https://api.minimax.io/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "MINIMAX_API_KEY",
        console_url: "https://platform.minimax.io/user-center/basic-information/interface-key",
        key_hint: None,
        models: &["MiniMax-M2"],
        excluded_models: &[],
        catalog_provider: Some("minimax"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "deepseek",
        label: "DeepSeek",
        description: "DeepSeek chat and reasoning models",
        base_url: "https://api.deepseek.com",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "DEEPSEEK_API_KEY",
        console_url: "https://platform.deepseek.com/api_keys",
        key_hint: Some("sk-"),
        models: &["deepseek-chat", "deepseek-reasoner"],
        excluded_models: &[],
        catalog_provider: Some("deepseek"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "mistral",
        label: "Mistral",
        description: "Mistral and Magistral models",
        base_url: "https://api.mistral.ai/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "MISTRAL_API_KEY",
        console_url: "https://console.mistral.ai/api-keys",
        key_hint: None,
        models: &["mistral-large-latest"],
        excluded_models: &[],
        catalog_provider: Some("mistral"),
        protocol_overrides: &[],
    },
    ProviderPreset {
        id: "huggingface",
        label: "Hugging Face",
        description: "Open models via the Hugging Face router",
        base_url: "https://router.huggingface.co/v1",
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        auth_header: None,
        api_key_env: "HUGGINGFACE_API_KEY",
        console_url: "https://huggingface.co/settings/tokens",
        key_hint: Some("hf_"),
        models: &[],
        excluded_models: &[],
        catalog_provider: Some("huggingface"),
        protocol_overrides: &[],
    },
];

/// Look up a preset by provider id (case-insensitive, legacy aliases accepted).
pub fn preset(id: &str) -> Option<&'static ProviderPreset> {
    let needle = id.trim().to_ascii_lowercase();
    let canonical = match needle.as_str() {
        "google-gemini" | "google" => "gemini",
        "vertexai" | "vertex-ai" | "google-vertex" => "vertex",
        "xai-grok" | "xai" => "grok",
        _ => needle.as_str(),
    };
    PRESETS.iter().find(|p| p.id == canonical)
}

/// Whether a model id matches a simple glob (`*` wildcard anywhere).
pub fn matches_model_pattern(pattern: &str, model: &str) -> bool {
    let (p, m) = (pattern.to_ascii_lowercase(), model.to_ascii_lowercase());
    if let Some(prefix) = p.strip_suffix('*') {
        return m.starts_with(prefix);
    }
    p == m
}

/// The wire a model id should use on a preset (protocol overrides win).
pub fn wire_for_model(preset: &ProviderPreset, model: &str) -> Wire {
    for (pattern, wire) in preset.protocol_overrides {
        if matches_model_pattern(pattern, model) {
            return *wire;
        }
    }
    preset.wire
}

/// Filter a discovered model list: excluded free-tier patterns are dropped.
pub fn filter_models(preset: &ProviderPreset, models: Vec<String>) -> Vec<String> {
    models
        .into_iter()
        .filter(|m| {
            !preset
                .excluded_models
                .iter()
                .any(|pat| matches_model_pattern(pat, m))
        })
        .collect()
}

/// Infer the wire protocol from a provider id, base URL, or model id.
pub fn infer_wire(provider_id: &str, base_url: &str, model: &str) -> Wire {
    if let Some(p) = preset(provider_id) {
        return p.wire;
    }
    let base = base_url.to_ascii_lowercase();
    let pid = provider_id.to_ascii_lowercase();
    if base.contains("anthropic.com") {
        return Wire::Anthropic;
    }
    if base.contains("aiplatform") || pid.contains("vertex") {
        return Wire::VertexAi;
    }
    if base.contains("generativelanguage") {
        return Wire::GoogleGenAi;
    }
    if provider_id.starts_with("claude") || model.starts_with("claude") {
        return Wire::Anthropic;
    }
    if provider_id.starts_with("gemini") || model.starts_with("gemini") {
        return Wire::GoogleGenAi;
    }
    Wire::OpenAiChat
}
