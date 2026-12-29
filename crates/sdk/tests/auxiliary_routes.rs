//! Auxiliary route resolution and auto-route title tests (spec 0046a).

mod auxiliary_support;

use std::sync::{Arc, Mutex};

use auxiliary_support::{MockResponse, harness_in, read_config, serve, sse_text, write_config};
use omnicode_providers::{AuxRouteKind, AuxTask};
use omnicode_sdk::runtime_config::resolve_aux_ladder;
use omnicode_sdk::{PRE_AUXILIARY_CALL, resolve_aux_runtime};

#[test]
fn route_resolution_precedence_pin_and_auto() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let extra = r#"
[auxiliary.title]
provider = "aux"
model = "aux-small"
effort = "low"

[auxiliary.compression]
model = "tiny"

[auxiliary.vision]
provider = "auto"
model = ""
base_url = ""

[auxiliary.curator]
base_url = "http://127.0.0.1:9999/v1"

[auxiliary.search_summary]
effort = "minimal"

[auxiliary.memory_consolidation]
provider = "aux"
model = "consolidate"
base_url = "https://override.example.invalid/v1"
"#;
    write_config(
        &home,
        "https://main.example.invalid",
        "https://aux.example.invalid",
        extra,
    );
    unsafe {
        std::env::set_var("OMNICODE_SDK_W3_MAIN_KEY", "sk-main");
        std::env::set_var("OMNICODE_SDK_W3_AUX_KEY", "sk-aux");
    }
    let config = read_config(&home);

    // Pinned provider/model/effort on the task block.
    let title = resolve_aux_runtime(&config, &home, AuxTask::Title).unwrap();
    assert_eq!(title.kind, AuxRouteKind::Pinned);
    assert_eq!(title.runtime.provider.id, "aux");
    assert_eq!(
        title.runtime.provider.base_url,
        "https://aux.example.invalid/v1"
    );
    assert_eq!(title.runtime.model, "aux-small");
    assert_eq!(title.runtime.effort, "low");

    // Model-only pin keeps the main provider and resolves `[compaction].model`
    // precedence behind a pinned aux compression route later.
    let compression = resolve_aux_runtime(&config, &home, AuxTask::Compression).unwrap();
    assert_eq!(compression.kind, AuxRouteKind::Pinned);
    assert_eq!(compression.runtime.provider.id, "local");
    assert_eq!(compression.runtime.model, "tiny");
    assert_eq!(compression.runtime.effort, "medium");

    // `provider = "auto"` + blank placeholders follow the main model.
    let vision = resolve_aux_runtime(&config, &home, AuxTask::Vision).unwrap();
    assert_eq!(vision.kind, AuxRouteKind::Auto);
    assert_eq!(vision.runtime.provider.id, "local");
    assert_eq!(vision.runtime.model, "main-model");
    assert_eq!(vision.runtime.effort, "medium");

    // Base URL alone pins a custom endpoint; loopback HTTP gets local egress.
    let curator = resolve_aux_runtime(&config, &home, AuxTask::Curator).unwrap();
    assert_eq!(curator.kind, AuxRouteKind::Pinned);
    assert_eq!(curator.runtime.provider.id, "local");
    assert_eq!(curator.runtime.model, "main-model");
    assert_eq!(
        curator.runtime.provider.base_url,
        "http://127.0.0.1:9999/v1"
    );
    assert!(curator.runtime.policy.allow_private_network);

    // Effort-only override stays on the auto route.
    let search = resolve_aux_runtime(&config, &home, AuxTask::SearchSummary).unwrap();
    assert_eq!(search.kind, AuxRouteKind::Auto);
    assert_eq!(search.runtime.provider.id, "local");
    assert_eq!(search.runtime.model, "main-model");
    assert_eq!(search.runtime.effort, "minimal");

    // Provider pin + base_url override beats the provider's configured URL.
    let memory = resolve_aux_runtime(&config, &home, AuxTask::MemoryConsolidation).unwrap();
    assert_eq!(memory.kind, AuxRouteKind::Pinned);
    assert_eq!(memory.runtime.provider.id, "aux");
    assert_eq!(
        memory.runtime.provider.base_url,
        "https://override.example.invalid/v1"
    );
    assert_eq!(memory.runtime.model, "consolidate");
    assert_eq!(memory.runtime.effort, "medium");
}

#[test]
fn title_generation_auto_route_uses_main_provider_when_configured() {
    let dir = tempfile::tempdir().unwrap();
    let (main, main_reqs) = serve(vec![
        MockResponse::Sse(sse_text("Main answer.")),
        MockResponse::Sse(sse_text("Auto Route Title")),
    ]);
    let (aux, aux_reqs) = serve(vec![]);
    let harness = harness_in(
        &dir,
        &main,
        &aux,
        "[auxiliary.title]\nprovider = \"auto\"\nmodel = \"\"\n",
    );
    let handle = harness.create_session("Auto Title").unwrap();
    let observed = Arc::new(Mutex::new(Vec::new()));
    let sink = observed.clone();
    handle.on_event(move |event| sink.lock().unwrap().push(event));

    handle.prompt("summarize the build layout").unwrap();

    assert_eq!(handle.meta().title, "Auto Route Title");
    let main_requests = main_reqs.lock().unwrap();
    assert_eq!(main_requests.len(), 2, "{main_requests:?}");
    assert!(main_requests.iter().all(|body| body.contains("main-model")));
    assert!(aux_reqs.lock().unwrap().is_empty());
    let events = observed.lock().unwrap();
    let pre = events
        .iter()
        .find(|event| event.kind == PRE_AUXILIARY_CALL)
        .expect("pre event");
    assert_eq!(pre.payload["provider"], "local");
    assert_eq!(pre.payload["model"], "main-model");
    assert_eq!(pre.payload["route"], "auto");
    assert_eq!(pre.payload["aux_task"], "title");
}

#[test]
fn provider_key_lists_resolve_env_then_store_in_order_without_debug_leaks() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let config_text = r#"
[model]
provider = "local"
model = "local/main-model"
effort = "medium"

[providers.local]
base_url = "https://main.example.invalid/v1"
auth = "bearer"
api_key_env = "OMNICODE_SDK_W4_KEY1"
api_key_envs = ["OMNICODE_SDK_W4_KEY2"]
allow_private_network = false
"#;
    std::fs::write(home.join("config.toml"), config_text).unwrap();
    unsafe {
        std::env::set_var("OMNICODE_SDK_W4_KEY1", "sk-env-1");
        std::env::set_var("OMNICODE_SDK_W4_KEY2", "sk-env-2, sk-env-3");
    }
    omnicode_egress::CredentialStore::new(&home)
        .set_keys("local", &["sk-store-4".into()])
        .unwrap();
    let config = read_config(&home);
    let runtime =
        omnicode_sdk::runtime_config::resolve_runtime(&config, &home, "local/main-model").unwrap();
    assert_eq!(
        runtime.provider.api_keys,
        vec!["sk-env-1", "sk-env-2", "sk-env-3", "sk-store-4"]
    );
    assert_eq!(runtime.provider.api_key.as_deref(), Some("sk-env-1"));
    let debug = format!("{:?}", runtime.provider);
    assert!(!debug.contains("sk-env-1"), "{debug}");
    assert!(!debug.contains("sk-store-4"), "{debug}");
    assert!(debug.contains("<redacted>"));
    let aux = resolve_aux_runtime(&config, &home, AuxTask::Title).unwrap();
    assert_eq!(aux.runtime.provider.api_keys.len(), 4);
}

#[test]
fn ladder_orders_primary_fallback_entries_and_main_dedupe() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let extra = r#"
[providers.aux2]
base_url = "https://aux2.example.invalid/v1"
auth = "bearer"
api_key_env = "OMNICODE_SDK_W3_AUX_KEY"
allow_private_network = false

[auxiliary.title]
provider = "aux"
model = "primary-title"

[[auxiliary.title.fallback_chain]]
provider = "aux2"
model = "backup-1"
effort = "low"

[[auxiliary.title.fallback_chain]]
provider = "aux"
model = "primary-title"

[[auxiliary.title.fallback_chain]]
provider = "aux2"
model = "backup-2"
"#;
    write_config(
        &home,
        "https://main.example.invalid",
        "https://aux.example.invalid",
        extra,
    );
    unsafe {
        std::env::set_var("OMNICODE_SDK_W3_MAIN_KEY", "sk-main");
        std::env::set_var("OMNICODE_SDK_W3_AUX_KEY", "sk-aux");
    }
    let config = read_config(&home);
    let ladder = resolve_aux_ladder(&config, &home, AuxTask::Title).unwrap();
    let labels: Vec<String> = ladder
        .iter()
        .map(|entry| format!("{}/{}", entry.runtime.provider.id, entry.runtime.model))
        .collect();
    assert_eq!(
        labels,
        vec![
            "aux/primary-title",
            "aux2/backup-1",
            "aux2/backup-2",
            "local/main-model"
        ]
    );
    assert_eq!(ladder[0].kind, AuxRouteKind::Pinned);
    assert_eq!(ladder[1].kind, AuxRouteKind::Pinned);
    assert_eq!(ladder[1].runtime.effort, "low");
    assert_eq!(ladder[3].kind, AuxRouteKind::Auto);
}
