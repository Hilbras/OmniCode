//! Builtin vendor/model catalog view for `/provider` and `/model`.
//!
//! Thin view over `omnicode_providers::presets` so the TUI, the SDK runtime
//! and the provider adapters can never disagree about ids, endpoints or auth.

use omnicode_providers::{AuthStyle, ProviderPreset, Wire, preset, presets::PRESETS};

/// One builtin provider row for the TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinProvider {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub base_url: &'static str,
    pub api_key_env: &'static str,
    pub console_url: &'static str,
    pub key_hint: Option<&'static str>,
    pub wire: Wire,
    pub auth: AuthStyle,
    pub models: &'static [&'static str],
}

fn view(p: &ProviderPreset) -> BuiltinProvider {
    BuiltinProvider {
        id: p.id,
        label: p.label,
        description: p.description,
        base_url: p.base_url,
        api_key_env: p.api_key_env,
        console_url: p.console_url,
        key_hint: p.key_hint,
        wire: p.wire,
        auth: p.auth,
        models: p.models,
    }
}

/// All builtin vendors in the old TUI's order.
pub fn builtin_providers() -> Vec<BuiltinProvider> {
    PRESETS.iter().map(view).collect()
}

/// Look up a builtin vendor by id.
pub fn builtin_provider(id: &str) -> Option<BuiltinProvider> {
    preset(id).map(view)
}

/// `(provider, model, efforts)` rows for the model picker when config has no models yet.
pub fn builtin_models() -> Vec<(&'static str, &'static str, &'static [&'static str])> {
    // Old model picker order: Anthropic, OpenAI, Google Gemini, then the rest.
    const ORDER: [&str; 3] = ["anthropic", "openai", "gemini"];
    let mut ordered: Vec<&ProviderPreset> = Vec::new();
    for id in ORDER {
        if let Some(p) = preset(id) {
            ordered.push(p);
        }
    }
    for p in PRESETS {
        if !ORDER.contains(&p.id) {
            ordered.push(p);
        }
    }
    let mut out = Vec::new();
    for p in ordered {
        for &m in p.models {
            let efforts: &'static [&'static str] = if ORDER.contains(&p.id) {
                &["low", "medium", "high"]
            } else {
                &[]
            };
            out.push((p.id, m, efforts));
        }
    }
    out
}

/// Auth scheme string written into `config.toml` for a preset.
pub fn auth_config(p: &BuiltinProvider) -> (&'static str, Option<String>) {
    match p.auth {
        AuthStyle::Bearer => ("bearer", None),
        AuthStyle::ApiKey => ("api_key", None),
        AuthStyle::None => ("none", None),
        AuthStyle::CustomHeader => {
            let header = preset(p.id)
                .and_then(|x| x.auth_header)
                .unwrap_or("x-goog-api-key")
                .to_string();
            ("custom_header", Some(header))
        }
    }
}
