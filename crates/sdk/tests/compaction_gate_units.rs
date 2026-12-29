//! Dual-layer compression gate + trigger table / ratio precedence tests (0045a).

use std::collections::BTreeMap;

use omnicode_config::{CompactionSection, ResolvedCompactionConfig};
use omnicode_providers::Message;
use omnicode_sdk::compaction_thresholds::{
    ThresholdLayer, derive_agent_threshold, derive_hygiene_threshold, evaluate_gate,
    protected_bounds, resolve_model_ratio, threshold_tokens,
};
use omnicode_sdk::events::SdkEvent;
use serde_json::json;

fn ev(seq: u64, kind: &str, payload: serde_json::Value) -> SdkEvent {
    SdkEvent {
        seq,
        kind: kind.into(),
        ts: 1_000 + seq as i64,
        session_id: "s".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    }
}

#[test]
fn dual_layers_hygiene_safety_net_requires_four_messages() {
    let config = ResolvedCompactionConfig::default();
    // Window 100K: agent effective ratio 0.75 -> 75K; hygiene 0.85 -> 85K.
    let window = 100_000;
    // Four messages totaling ~90K tokens (22.5K tokens each = 90K chars).
    let each = "x".repeat(90_000); // 22_500 tokens per message
    let history4 = vec![
        Message::user(each.clone()),
        Message::user(each.clone()),
        Message::user(each.clone()),
        Message::user(each.clone()),
    ];
    let events = vec![ev(1, "prompt_submitted", json!({"text": "start"}))];
    let gate = evaluate_gate(&events, &history4, &config, "local", "m", window, 0);
    assert!(
        gate.deferred,
        "agent layer defers rough estimate without anchor"
    );
    assert!(gate.due);
    assert_eq!(gate.layer, Some(ThresholdLayer::Hygiene));
    assert!(gate.hygiene.threshold_tokens <= gate.tokens);
    assert!(gate.agent.threshold_tokens < gate.hygiene.threshold_tokens);

    // Hygiene requires history >= 4: with 3 messages the deferred agent gate
    // leaves compression to the next request's real usage.
    let history3 = history4[..3].to_vec();
    let gate = evaluate_gate(&events, &history3, &config, "local", "m", window, 0);
    assert!(!gate.due);
    assert_eq!(gate.layer, None);
}

#[test]
fn small_window_trigger_table_and_ratio_precedence() {
    let config = ResolvedCompactionConfig::default();
    // (window, expected effective ratio, expected threshold tokens)
    let table = [
        (1_000_000u64, 0.50, 500_000u64),
        (512_000, 0.50, 256_000),
        (200_000, 0.75, 150_000),
        (100_000, 0.75, 75_000),
        (64_000, 0.75, 54_400),
        (8_000, 0.75, 6_800),
        (2_000, 0.75, 1_700),
    ];
    for (window, ratio, expected) in table {
        let threshold = derive_agent_threshold(&config, "local", "test-model", window);
        assert_eq!(threshold.effective_ratio, ratio, "window {window}");
        assert_eq!(threshold.threshold_tokens, expected, "window {window}");
        assert_eq!(threshold.protect_first, 3);
        assert_eq!(threshold.protect_last, 20);
    }
    // Minimum-context floor at a large window.
    assert_eq!(threshold_tokens(1_000_000, 0.05, 64_000), 64_000);
    // Explicit ratio above 85% is honored when the floor does not bind.
    assert_eq!(threshold_tokens(1_000_000, 0.90, 64_000), 900_000);
    // Custom floor.
    assert_eq!(threshold_tokens(8_000, 0.75, 1_000), 6_000);
    assert_eq!(
        derive_hygiene_threshold(&config, 100_000).threshold_tokens,
        85_000
    );

    // Protected bounds keep first 3 / last 20 when the middle exists.
    assert_eq!(protected_bounds(30, 3, 20), (3, 10));
    assert_eq!(protected_bounds(5, 3, 20), (3, 3));

    // Ratio precedence: longest substring wins; provider-scoped breaks ties;
    // provider scope filters keys on other routes; default when no match.
    let mut thresholds = BTreeMap::new();
    thresholds.insert("test".to_string(), 0.3);
    thresholds.insert("test-model".to_string(), 0.4);
    thresholds.insert("local:test-model".to_string(), 0.6);
    thresholds.insert("other:test-model".to_string(), 0.9);
    assert_eq!(
        resolve_model_ratio(0.5, &thresholds, "local", "test-model"),
        0.6
    );
    assert_eq!(
        resolve_model_ratio(0.5, &thresholds, "remote", "test-model"),
        0.4
    );
    assert_eq!(
        resolve_model_ratio(0.5, &thresholds, "local", "test-x"),
        0.3
    );
    assert_eq!(resolve_model_ratio(0.5, &thresholds, "local", "gpt"), 0.5);

    // Config per-model overrides resolve into the effective ratio.
    let section = CompactionSection {
        trigger_ratio: Some(0.45),
        models: thresholds,
        ..Default::default()
    };
    let resolved = section.resolve();
    let threshold = derive_agent_threshold(&resolved, "local", "test-model", 1_000_000);
    assert_eq!(threshold.base_ratio, 0.6);
    assert_eq!(threshold.threshold_tokens, 600_000);
    let default_route = derive_agent_threshold(&resolved, "local", "gpt", 1_000_000);
    assert_eq!(default_route.base_ratio, 0.45);
}
