//! Unit tests for the compaction engine helpers (instruction, pre-shrink, auto trigger).

use omnicode_providers::Message;
use omnicode_sdk::compaction::*;
use omnicode_sdk::compaction_env::should_auto_compact;
use omnicode_sdk::compaction_instr::render_compaction_instruction;

#[test]
fn instruction_renders_custom_block_and_headings() {
    let plain = render_compaction_instruction(None);
    assert!(plain.contains("## Objective"));
    assert!(!plain.contains("Optional user instruction:"));
    let custom = render_compaction_instruction(Some("keep the API notes"));
    assert!(custom.contains("Optional user instruction:\nkeep the API notes"));
    assert!(summary_has_required_headings("## Objective\n- x"));
    assert!(!summary_has_required_headings("no headings here"));
}

#[test]
fn pre_shrink_keeps_newest_messages_within_budget() {
    let big = "x".repeat(4_000); // 1000 tokens each
    let history: Vec<Message> = (0..10)
        .map(|i| Message::user(format!("{big} {i}")))
        .collect();
    // 10k tokens, window 4k → shrink.
    let shrunk = pre_shrink_history(&history, "instr", 4_000);
    assert!(shrunk.len() < history.len());
    assert!(request_tokens(&shrunk) <= 4_000);
    // Unknown window → unchanged.
    assert_eq!(
        pre_shrink_history(&history, "instr", 0).len(),
        history.len()
    );
}

#[test]
fn auto_compaction_trigger() {
    let big = "x".repeat(4_000);
    let history = vec![Message::user(big)];
    assert!(!should_auto_compact(&history, 0));
    assert!(!should_auto_compact(&history, 100_000));
    assert!(should_auto_compact(&history, 1_000));
}
