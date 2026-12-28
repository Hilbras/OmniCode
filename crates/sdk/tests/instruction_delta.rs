//! Instruction value deltas + epochs tests (spec 0042d).

use std::collections::BTreeMap;
use std::fs;

use omnicode_config::Config;
use omnicode_providers::Role;
use omnicode_sdk::events::SdkEvent;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::instruction_delta::{
    self, REMOVED, content_hash, observe_delta, observe_sources, state_from_events,
};
use omnicode_sdk::{Harness, prompt_runtime, runtime_history};

fn ev(seq: u64, kind: &str, payload: serde_json::Value) -> SdkEvent {
    SdkEvent {
        seq,
        kind: kind.into(),
        ts: 0,
        session_id: "s-test".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    }
}

fn delta(pairs: &[(&str, &str)]) -> serde_json::Value {
    let map: BTreeMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    serde_json::to_value(map).unwrap()
}

fn hash_from(value: &serde_json::Value, key: &str) -> String {
    value["delta"][key].as_str().unwrap().to_string()
}

fn setup() -> (
    tempfile::TempDir,
    Harness,
    omnicode_sdk::SessionHandle,
    std::path::PathBuf,
) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("instructions").unwrap();
    (dir, harness, handle, work)
}

#[test]
fn delta_hash_removed_and_reordered_noop() {
    let h1 = content_hash("one");
    let h2 = content_hash("two");
    let h2b = content_hash("two-changed");
    let h3 = content_hash("three");
    let h4 = content_hash("four");
    assert_eq!(h1.len(), 64);
    assert!(h1.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(h1, content_hash("one"));

    let mut previous = BTreeMap::new();
    previous.insert("a".to_string(), h1.clone());
    previous.insert("b".to_string(), h2.clone());
    previous.insert("c".to_string(), h3.clone());
    let mut current = BTreeMap::new();
    current.insert("d".to_string(), h4.clone());
    current.insert("b".to_string(), h2b.clone());
    current.insert("a".to_string(), h1.clone());

    let diff = observe_delta(&previous, &current);
    assert!(!diff.contains_key("a"));
    assert_eq!(diff.get("b"), Some(&h2b));
    assert_eq!(diff.get("c").map(String::as_str), Some(REMOVED));
    assert_eq!(diff.get("d"), Some(&h4));

    // Reordered sources with identical values produce no delta.
    let mut reordered = BTreeMap::new();
    reordered.insert("c".to_string(), h3);
    reordered.insert("b".to_string(), h2);
    reordered.insert("a".to_string(), h1);
    assert!(observe_delta(&previous, &reordered).is_empty());

    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("AGENTS.md"), "PROJECT-RULES").unwrap();
    let sources = observe_sources(
        &Config::default(),
        temp.path(),
        Some("skill-a\nskill-b"),
        Some("plugin-section"),
    );
    let keys: Vec<&str> = sources.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(keys, vec!["identity", "agents", "skills", "plugins"]);
    assert!(sources[1].content.contains("PROJECT-RULES"));
    for source in &sources {
        assert_eq!(source.hash(), content_hash(&source.content));
    }
    let bare = observe_sources(&Config::default(), temp.path(), None, None);
    assert!(bare.iter().all(|s| s.key != "skills" && s.key != "plugins"));
}

#[test]
fn baseline_from_store_then_chronological_update() {
    let (_dir, _harness, handle, work) = setup();
    let config = Config::default();
    fs::write(work.join("AGENTS.md"), "OLD-AGENT-RULE").unwrap();

    let first = instruction_delta::sync_before_delivery(&handle, &config, &work, None)
        .unwrap()
        .expect("initial baseline event");
    assert_eq!(first.kind, "instructions_updated");
    assert_eq!(first.payload["initial"], true);
    assert!(first.payload.get("text").is_none());
    let old_agents = hash_from(&first.payload, "agents");
    assert_eq!(
        hash_from(&first.payload, "identity"),
        content_hash(&{
            let id = config.identity.resolve();
            format!("{}\n{}", id.name, id.slug)
        })
    );
    let events = handle.events().unwrap();
    let state = state_from_events(&events).unwrap();
    assert_eq!(state.epoch_start, first.seq);
    assert_eq!(state.baseline, state.current);
    let baseline = instruction_delta::baseline_values(&handle, &events)
        .unwrap()
        .unwrap();
    assert!(baseline["agents"].contains("OLD-AGENT-RULE"));
    assert!(baseline["identity"].contains("OmniCode"));

    // Unchanged sources emit nothing.
    assert!(
        instruction_delta::sync_before_delivery(&handle, &config, &work, None)
            .unwrap()
            .is_none()
    );

    // A changed AGENTS.md emits one delta + frozen chronological text.
    fs::write(work.join("AGENTS.md"), "NEW-AGENT-RULE").unwrap();
    let update = instruction_delta::sync_before_delivery(&handle, &config, &work, None)
        .unwrap()
        .expect("update event");
    assert_eq!(update.kind, "instructions_updated");
    assert!(update.payload.get("initial").is_none());
    assert_ne!(hash_from(&update.payload, "agents"), old_agents);
    let frozen = update.payload["text"].as_str().unwrap().to_string();
    assert!(frozen.contains("updated"), "{frozen}");
    assert!(frozen.contains("NEW-AGENT-RULE"), "{frozen}");

    // Frozen once: later source deletion does not rewrite the stored event,
    // and the chronological history replays the frozen text as a system message.
    fs::remove_file(work.join("AGENTS.md")).unwrap();
    let events = handle.events().unwrap();
    let stored = events.iter().find(|e| e.seq == update.seq).unwrap();
    assert_eq!(stored.payload["text"], frozen);
    let history = runtime_history::history_from_events(&events);
    assert!(
        history
            .iter()
            .any(|m| m.role == Role::System && m.text() == frozen)
    );

    // The baseline still renders the old stored value; live sources are ignored.
    let baseline = instruction_delta::baseline_values(&handle, &events)
        .unwrap()
        .unwrap();
    assert!(baseline["agents"].contains("OLD-AGENT-RULE"));
    assert!(!baseline["agents"].contains("NEW-AGENT-RULE"));
    let prompt = prompt_runtime::system_prompt_for_with_baseline(
        &handle,
        &config,
        &work,
        "claude-sonnet-4-5",
        false,
        None,
        None,
        Some(&baseline),
    )
    .system;
    assert!(prompt.contains("OLD-AGENT-RULE"));
    assert!(!prompt.contains("NEW-AGENT-RULE"));

    // Missing source emits `removed` while baseline keeps the old value.
    let removed = instruction_delta::sync_before_delivery(&handle, &config, &work, None)
        .unwrap()
        .expect("removal event");
    assert_eq!(removed.payload["delta"]["agents"], REMOVED);
    assert!(
        removed.payload["text"]
            .as_str()
            .unwrap()
            .contains("removed")
    );
    let state = state_from_events(&handle.events().unwrap()).unwrap();
    assert!(!state.current.contains_key("agents"));
    assert!(state.baseline.contains_key("agents"));
}

#[test]
fn epoch_resets_at_compaction_end() {
    let h_old = content_hash("old");
    let h_new = content_hash("new");
    let h_v3 = content_hash("v3");
    let events = vec![
        ev(1, "prompt_submitted", serde_json::json!({"text": "one"})),
        ev(
            2,
            "instructions_updated",
            serde_json::json!({"initial": true, "delta": delta(&[("a", &h_old)])}),
        ),
        ev(3, "prompt_submitted", serde_json::json!({"text": "two"})),
        ev(
            4,
            "instructions_updated",
            serde_json::json!({"delta": delta(&[("a", &h_new)]), "text": "new"}),
        ),
        ev(
            5,
            "compaction_completed",
            serde_json::json!({"summary": "s"}),
        ),
        ev(6, "prompt_submitted", serde_json::json!({"text": "three"})),
        ev(
            7,
            "instructions_updated",
            serde_json::json!({"delta": delta(&[("a", &h_v3)]), "text": "v3"}),
        ),
    ];
    let state = state_from_events(&events).unwrap();
    assert_eq!(state.epoch_start, 5);
    assert_eq!(state.baseline.get("a"), Some(&h_new));
    assert_eq!(state.current.get("a"), Some(&h_v3));

    // Before compaction the baseline was still the original value.
    let earlier = state_from_events(&events[..4]).unwrap();
    assert_eq!(earlier.epoch_start, 2);
    assert_eq!(earlier.baseline.get("a"), Some(&h_old));
    assert_eq!(earlier.current.get("a"), Some(&h_new));
}
