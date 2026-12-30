//! Config merge tests: managed tier wins, defaults are safe.

use omnicode_config::{Config, Layer, PermissionMode, parse_toml};

fn merge(layers: &[(Layer, Config)]) -> Config {
    omnicode_config::merge(layers)
}

#[test]
fn defaults_are_safe() {
    let c = Config::default();
    assert_eq!(c.permissions.mode, PermissionMode::Auto);
    assert!(c.sandbox.enabled);
    assert!(c.permissions.hard_deny.iter().any(|p| p.contains(".ssh")));
    assert!(c.sandbox.net_allow.is_empty());
}

#[test]
fn toml_parses_partial_documents() {
    let c = parse_toml("[model]\nprovider = \"openai\"\n").unwrap();
    assert_eq!(c.model.provider, "openai");
    assert_eq!(c.model.effort, "medium");
}

#[test]
fn unknown_fields_are_rejected() {
    assert!(parse_toml("[model]\nnope = 1\n").is_err());
}

#[test]
fn managed_layer_cannot_be_overridden() {
    let global = parse_toml("[permissions]\nmode = \"yolo\"\n").unwrap();
    let managed =
        parse_toml("[permissions]\nmode = \"manual\"\n[model]\nprovider = \"anthropic\"\n")
            .unwrap();
    let merged = merge(&[(Layer::Global, global), (Layer::Managed, managed)]);
    assert_eq!(merged.permissions.mode, PermissionMode::Manual);
    assert_eq!(merged.model.provider, "anthropic");
}

#[test]
fn identity_defaults_and_toml_parsing() {
    let c = Config::default();
    assert_eq!(c.identity.name, "OmniCode");
    assert_eq!(c.identity.slug, "");
    let resolved = c.identity.resolve();
    assert_eq!(resolved.name, "OmniCode");
    assert_eq!(resolved.slug, "omnicode");

    let parsed =
        parse_toml("[identity]\nname = \"Astra Studio\"\nslug = \"Astra-Tools\"\n").unwrap();
    assert_eq!(parsed.identity.name, "Astra Studio");
    assert_eq!(parsed.identity.slug, "Astra-Tools");
    let resolved = parsed.identity.resolve();
    assert_eq!(resolved.name, "Astra Studio");
    assert_eq!(resolved.slug, "astra-tools");

    let derived = parse_toml("[identity]\nname = \"Astra Studio\"\n").unwrap();
    assert_eq!(derived.identity.resolve().slug, "astra-studio");
}

#[test]
fn identity_unknown_fields_are_rejected() {
    assert!(parse_toml("[identity]\nnope = 1\n").is_err());
}

#[test]
fn identity_merges_and_managed_wins() {
    let global = parse_toml("[identity]\nname = \"Global\"\nslug = \"global\"\n").unwrap();
    let managed = parse_toml("[identity]\nname = \"Managed\"\n").unwrap();
    let merged = merge(&[(Layer::Global, global), (Layer::Managed, managed)]);
    assert_eq!(merged.identity.name, "Managed");
    assert_eq!(merged.identity.slug, "");
    assert_eq!(merged.identity.resolve().slug, "managed");
}

#[test]
fn agents_and_secondary_model_parse_and_merge() {
    let global = parse_toml(
        "[agents]\nextra_agent_dirs = [\"~/global-agents\"]\n[secondary_model]\ndefault_model = \"fast\"\n[secondary_model.models.fast]\nprovider = \"anthropic\"\nmodel = \"haiku\"\n",
    )
    .unwrap();
    let project = parse_toml(
        "[agents]\nextra_agent_dirs = [\"project-agents\"]\n[secondary_model]\nmodels = { deep = { provider = \"openai\", model = \"gpt-5\", effort = \"high\" } }\n",
    )
    .unwrap();
    let merged = merge(&[(Layer::Global, global), (Layer::Project, project)]);
    assert_eq!(merged.agents.extra_agent_dirs, vec!["project-agents"]);
    assert_eq!(
        merged.secondary_model.default_model.as_deref(),
        Some("fast")
    );
    assert_eq!(
        merged.secondary_model.models["deep"].effort.as_deref(),
        Some("high")
    );
    assert!(parse_toml("[agents]\nbogus = 1\n").is_err());
    assert!(parse_toml("[secondary_model]\nbogus = true\n").is_err());
}

#[test]
fn auxiliary_section_parses_merges_and_managed_resets() {
    let global = parse_toml(
        "[auxiliary.title]\nprovider = \"local\"\nmodel = \"small\"\nbase_url = \"http://127.0.0.1:9000/v1\"\n",
    )
    .unwrap();
    let project = parse_toml(
        "[auxiliary.title]\nprovider = \"auto\"\nmodel = \"\"\n[auxiliary.compression]\nmodel = \"tiny\"\n",
    )
    .unwrap();
    let merged = merge(&[(Layer::Global, global), (Layer::Project, project)]);
    assert_eq!(merged.auxiliary.title.provider.as_deref(), Some("auto"));
    assert_eq!(merged.auxiliary.title.model.as_deref(), Some(""));
    assert_eq!(
        merged.auxiliary.title.base_url.as_deref(),
        Some("http://127.0.0.1:9000/v1")
    );
    assert_eq!(merged.auxiliary.compression.model.as_deref(), Some("tiny"));
    assert!(parse_toml("[auxiliary.title]\napi_key = \"x\"\n").is_err());
    assert!(parse_toml("[auxiliary]\nbogus = \"x\"\n").is_err());

    let managed = parse_toml("[auxiliary.vision]\nmodel = \"managed-vision\"\n").unwrap();
    let merged = merge(&[(Layer::Global, merged), (Layer::Managed, managed)]);
    assert_eq!(merged.auxiliary.title.model, None);
    assert_eq!(
        merged.auxiliary.vision.model.as_deref(),
        Some("managed-vision")
    );
}

#[test]
fn provider_entry_parses_key_env_list_and_auxiliary_fallback_chain() {
    let cfg = parse_toml(
        r#"
[providers.local]
base_url = "https://example.invalid/v1"
auth = "bearer"
api_key_env = "KEY_1"
api_key_envs = ["KEY_2", "KEY_3"]
models = ["m"]

[auxiliary.title]
provider = "local"
model = "m"
fallback_to_main = false

[[auxiliary.title.fallback_chain]]
provider = "local"
model = "backup"
effort = "low"
"#,
    )
    .unwrap();
    let entry = &cfg.providers["local"];
    assert_eq!(entry.api_key_env.as_deref(), Some("KEY_1"));
    assert_eq!(entry.api_key_envs, vec!["KEY_2", "KEY_3"]);
    assert_eq!(cfg.auxiliary.title.fallback_to_main, Some(false));
    assert_eq!(cfg.auxiliary.title.fallback_chain.len(), 1);
    assert_eq!(cfg.auxiliary.title.fallback_chain[0].model, "backup");
    assert!(parse_toml("[providers.local]\napi_key_envs = \"not-a-list\"\n").is_err());
    assert!(
        parse_toml(
            "[[auxiliary.title.fallback_chain]]\nprovider = \"p\"\nmodel = \"m\"\nunknown = 1\n"
        )
        .is_err()
    );
}

#[test]
fn subagent_timeout_parses_and_merges() {
    let global = parse_toml("[subagent]\ntimeout_ms = 1500\n").unwrap();
    let project = parse_toml("[model]\nmodel = \"x\"\n").unwrap();
    let merged = merge(&[(Layer::Global, global), (Layer::Project, project)]);
    assert_eq!(merged.subagent.timeout_ms, Some(1500));
    let project_override = parse_toml("[subagent]\ntimeout_ms = 0\n").unwrap();
    let merged = merge(&[
        (
            Layer::Global,
            parse_toml("[subagent]\ntimeout_ms = 1500\n").unwrap(),
        ),
        (Layer::Project, project_override),
    ]);
    assert_eq!(merged.subagent.timeout_ms, Some(0));
    assert!(parse_toml("[subagent]\nnope = 1\n").is_err());
}

#[test]
fn background_parses_and_merges_layers() {
    let global = parse_toml(
        "[background]\nmax_running_tasks = 4\nbash_task_timeout_s = 120\nkeep_alive_on_exit = true\n",
    )
    .unwrap();
    let project =
        parse_toml("[background]\nbash_task_timeout_s = 30\nprint_max_turns = 7\n").unwrap();
    let merged = merge(&[(Layer::Global, global), (Layer::Project, project)]);
    assert_eq!(merged.background.max_running_tasks, Some(4));
    assert_eq!(merged.background.bash_task_timeout_s, Some(30));
    assert_eq!(merged.background.keep_alive_on_exit, Some(true));
    assert_eq!(merged.background.print_max_turns, Some(7));
    assert!(parse_toml("[background]\nnope = 1\n").is_err());
}

#[test]
fn cron_and_automation_parse_and_merge() {
    let global = parse_toml(
        "[cron]\ntimeout_s = 300\ngrace_minutes = 2\nno_jitter = false\ntimezone = \"UTC\"\n[automation]\nenabled = true\nmax_parallel_jobs = 3\n",
    )
    .unwrap();
    let project =
        parse_toml("[cron]\ntimeout_s = 0\nno_jitter = true\n[automation]\nenabled = false\n")
            .unwrap();
    let merged = merge(&[(Layer::Global, global), (Layer::Project, project)]);
    assert_eq!(merged.cron.timeout_s, Some(0));
    assert_eq!(merged.cron.grace_minutes, Some(2));
    assert_eq!(merged.cron.no_jitter, Some(true));
    assert_eq!(merged.cron.timezone.as_deref(), Some("UTC"));
    assert_eq!(merged.automation.enabled, Some(false));
    assert_eq!(merged.automation.max_parallel_jobs, Some(3));
    assert!(parse_toml("[cron]\nbogus = 1\n").is_err());
    assert!(parse_toml("[automation]\nbogus = 1\n").is_err());
}

#[test]
fn memory_and_experimental_parse_merge_and_resolve() {
    let global = parse_toml(
        "[memory]\nenabled = true\ndir = \"global-mem\"\nmaxContentChars = 1234\n[experimental]\nmemory = true\n",
    )
    .unwrap();
    let project = parse_toml(
        "[memory]\ndir = \"project-mem\"\nmax_content_chars = 2500\n[experimental]\nmemory = false\n",
    )
    .unwrap();
    let merged = merge(&[(Layer::Global, global), (Layer::Project, project)]);
    assert_eq!(merged.memory.enabled, Some(true));
    assert_eq!(merged.memory.dir.as_deref(), Some("project-mem"));
    assert_eq!(merged.memory.max_content_chars, Some(2500));
    assert_eq!(merged.experimental.memory, Some(false));
    let resolved = merged.memory.resolve(merged.experimental.resolve_memory());
    assert!(!resolved.enabled, "feature gate off disables memory");
    assert_eq!(resolved.dir.as_deref(), Some("project-mem"));
    assert_eq!(resolved.max_content_chars, 2500);

    let managed = parse_toml(
        "[memory]\nenabled = true\ndir = \"managed-mem\"\n[experimental]\nmemory = true\n",
    )
    .unwrap();
    let merged = merge(&[
        (
            Layer::Global,
            parse_toml("[memory]\ndir = \"global-mem\"\n").unwrap(),
        ),
        (Layer::Managed, managed),
    ]);
    assert_eq!(merged.memory.dir.as_deref(), Some("managed-mem"));
    assert!(merged.experimental.resolve_memory());
    assert!(merged.memory.resolve(true).enabled);

    // Both switches must be on.
    let disabled_setting = parse_toml("[memory]\nenabled = false\n").unwrap();
    assert!(!disabled_setting.memory.resolve(true).enabled);
    let disabled_flag = parse_toml("[experimental]\nmemory = false\n").unwrap();
    assert!(
        !parse_toml("[memory]\nenabled = true\n")
            .unwrap()
            .memory
            .resolve(disabled_flag.experimental.resolve_memory())
            .enabled
    );

    assert!(parse_toml("[memory]\nbogus = 1\n").is_err());
    assert!(parse_toml("[experimental]\nbogus = true\n").is_err());

    // Env overrides win (and are cleaned up).
    unsafe {
        std::env::remove_var("OMNICODE_EXPERIMENTAL_MEMORY");
        std::env::remove_var("OMNICODE_MEMORY_DIR");
        std::env::remove_var("OMNICODE_MEMORY_MAX_CONTENT_CHARS");
        std::env::remove_var("OMNICODE_MEMORY_ENABLED");
    }
    let env = parse_toml(
        "[memory]\nenabled = false\ndir = \"config-mem\"\nmax_content_chars = 900\n[experimental]\nmemory = false\n",
    )
    .unwrap();
    let resolved = env.memory.resolve(env.experimental.resolve_memory());
    assert!(!resolved.enabled);
    assert_eq!(resolved.dir.as_deref(), Some("config-mem"));
    assert_eq!(resolved.max_content_chars, 900);
    unsafe {
        std::env::set_var("OMNICODE_EXPERIMENTAL_MEMORY", "1");
        std::env::set_var("OMNICODE_MEMORY_ENABLED", "1");
        std::env::set_var("OMNICODE_MEMORY_DIR", "  /tmp/env-mem  ");
        std::env::set_var("OMNICODE_MEMORY_MAX_CONTENT_CHARS", "3210");
    }
    let resolved = env.memory.resolve(env.experimental.resolve_memory());
    assert!(resolved.enabled);
    assert_eq!(resolved.dir.as_deref(), Some("/tmp/env-mem"));
    assert_eq!(resolved.max_content_chars, 3210);
    unsafe {
        std::env::remove_var("OMNICODE_EXPERIMENTAL_MEMORY");
        std::env::remove_var("OMNICODE_MEMORY_DIR");
        std::env::remove_var("OMNICODE_MEMORY_MAX_CONTENT_CHARS");
        std::env::remove_var("OMNICODE_MEMORY_ENABLED");
    }
}

#[test]
fn sandbox_parses_deny_read_paths_and_cgroup_limits() {
    let c = parse_toml(
        "[sandbox]\nmode = \"required\"\nbackend = \"landlock\"\n\
         deny_read_paths = [\"/ws/.env\", \"/ws/secrets\"]\n\
         cgroup_memory_mb = 256\ncgroup_pids_max = 32\n",
    )
    .unwrap();
    assert_eq!(c.sandbox.mode.as_deref(), Some("required"));
    assert_eq!(c.sandbox.backend.as_deref(), Some("landlock"));
    assert_eq!(
        c.sandbox.deny_read_paths,
        vec!["/ws/.env".to_string(), "/ws/secrets".to_string()]
    );
    assert_eq!(c.sandbox.cgroup_memory_mb, Some(256));
    assert_eq!(c.sandbox.cgroup_pids_max, Some(32));
}
