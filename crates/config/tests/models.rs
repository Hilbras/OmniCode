//! `[models.<alias>]` overrides and `OMNICODE_MODEL_*` env synthesis (spec 0029b).

use omnicode_config::{Config, Layer, ModelOverrideSection, env_model_from_env, merge};

#[test]
fn models_table_parses_and_rejects_unknown_fields() {
    let config: Config = toml::from_str(
        r#"
[models."anthropic/claude-sonnet"]
max_context_size = 200000
max_output_size = 8192
thinking_effort = "high"
capabilities = ["image_in", "thinking"]
reasoning_key = "reasoning_content"
adaptive_thinking = true
display_name = "Claude Sonnet"

[models.local-qwen]
max_context_size = 32768
"#,
    )
    .unwrap();
    let claude = &config.models["anthropic/claude-sonnet"];
    assert_eq!(claude.max_context_size, Some(200_000));
    assert_eq!(claude.max_output_size, Some(8_192));
    assert_eq!(claude.thinking_effort.as_deref(), Some("high"));
    assert_eq!(
        claude.capabilities,
        Some(vec!["image_in".to_string(), "thinking".to_string()])
    );
    assert_eq!(claude.reasoning_key.as_deref(), Some("reasoning_content"));
    assert_eq!(claude.adaptive_thinking, Some(true));
    assert_eq!(claude.display_name.as_deref(), Some("Claude Sonnet"));
    assert_eq!(config.models["local-qwen"].max_context_size, Some(32_768));
    assert!(toml::from_str::<Config>("[models.x]\nbogus = 1\n").is_err());
}

#[test]
fn models_merge_field_wise_for_global_and_project_and_managed_replaces() {
    let global: Config = toml::from_str(
        r#"
[models."openai/gpt-5"]
max_context_size = 100000
display_name = "GPT-5"
"#,
    )
    .unwrap();
    let project: Config = toml::from_str(
        r#"
[models."openai/gpt-5"]
max_context_size = 200000
max_output_size = 4096
"#,
    )
    .unwrap();
    let merged = merge(&[
        (Layer::Global, global.clone()),
        (Layer::Project, project.clone()),
    ]);
    let entry = &merged.models["openai/gpt-5"];
    assert_eq!(entry.max_context_size, Some(200_000));
    assert_eq!(entry.max_output_size, Some(4_096));
    assert_eq!(entry.display_name.as_deref(), Some("GPT-5"));

    let managed: Config = toml::from_str(
        r#"
[models."openai/gpt-5"]
thinking_effort = "low"
"#,
    )
    .unwrap();
    let merged = merge(&[
        (Layer::Global, global),
        (Layer::Project, project),
        (Layer::Managed, managed),
    ]);
    assert_eq!(merged.models.len(), 1);
    let entry = &merged.models["openai/gpt-5"];
    assert_eq!(entry.thinking_effort.as_deref(), Some("low"));
    assert_eq!(entry.max_context_size, None);
    assert_eq!(entry.display_name, None);
    assert_eq!(
        merged.models["openai/gpt-5"],
        ModelOverrideSection {
            thinking_effort: Some("low".into()),
            ..Default::default()
        }
    );
}

struct EnvGuard(Vec<(&'static str, Option<String>)>);

impl EnvGuard {
    fn clear() -> Self {
        const KEYS: &[&str] = &[
            "OMNICODE_MODEL_NAME",
            "OMNICODE_MODEL_API_KEY",
            "OMNICODE_MODEL_PROVIDER_TYPE",
            "OMNICODE_MODEL_BASE_URL",
            "OMNICODE_MODEL_MAX_CONTEXT_SIZE",
            "OMNICODE_MODEL_MAX_OUTPUT_SIZE",
            "OMNICODE_MODEL_CAPABILITIES",
            "OMNICODE_MODEL_DISPLAY_NAME",
            "OMNICODE_MODEL_REASONING_KEY",
            "OMNICODE_MODEL_ADAPTIVE_THINKING",
            "OMNICODE_MODEL_THINKING_EFFORT",
        ];
        Self(
            KEYS.iter()
                .map(|key| (*key, std::env::var(key).ok()))
                .collect(),
        )
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (key, value) in &self.0 {
            // SAFETY: single-threaded test in this binary mutating test-only env.
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

#[test]
fn env_model_is_absent_without_name_and_validated_when_present() {
    let _guard = EnvGuard::clear();
    for key in [
        "OMNICODE_MODEL_NAME",
        "OMNICODE_MODEL_API_KEY",
        "OMNICODE_MODEL_PROVIDER_TYPE",
        "OMNICODE_MODEL_BASE_URL",
        "OMNICODE_MODEL_MAX_CONTEXT_SIZE",
        "OMNICODE_MODEL_MAX_OUTPUT_SIZE",
        "OMNICODE_MODEL_CAPABILITIES",
        "OMNICODE_MODEL_DISPLAY_NAME",
        "OMNICODE_MODEL_REASONING_KEY",
        "OMNICODE_MODEL_ADAPTIVE_THINKING",
        "OMNICODE_MODEL_THINKING_EFFORT",
    ] {
        // SAFETY: test-only env mutation guarded by EnvGuard.
        unsafe { std::env::remove_var(key) };
    }
    assert!(env_model_from_env().unwrap().is_none());
    // SAFETY: test-only env mutation guarded by EnvGuard.
    unsafe { std::env::set_var("OMNICODE_MODEL_NAME", "my-model") };
    let err = env_model_from_env().unwrap_err();
    assert!(err.to_string().contains("OMNICODE_MODEL_API_KEY"));
    // SAFETY: test-only env mutation guarded by EnvGuard.
    unsafe {
        std::env::set_var("OMNICODE_MODEL_API_KEY", "secret-key");
        std::env::set_var("OMNICODE_MODEL_PROVIDER_TYPE", "openai_responses");
        std::env::set_var("OMNICODE_MODEL_MAX_OUTPUT_SIZE", "4096");
        std::env::set_var("OMNICODE_MODEL_CAPABILITIES", "image_in, thinking, tools");
    }
    let model = env_model_from_env().unwrap().unwrap();
    assert_eq!(model.model, "my-model");
    assert_eq!(model.api_key, "secret-key");
    assert_eq!(model.provider_type, "openai-responses");
    assert_eq!(model.base_url, "https://api.openai.com/v1");
    assert_eq!(model.max_context_size, 262_144);
    assert_eq!(model.max_output_size, Some(4_096));
    assert_eq!(
        model.capabilities,
        vec![
            "image_in".to_string(),
            "thinking".to_string(),
            "tools".to_string()
        ]
    );
    // SAFETY: test-only env mutation guarded by EnvGuard.
    unsafe { std::env::set_var("OMNICODE_MODEL_MAX_CONTEXT_SIZE", "not-a-number") };
    assert!(env_model_from_env().is_err());
}
