//! Unit tests for compaction_core (strategy + token estimation).

use omnicode_config::ResolvedCompactionConfig;
use omnicode_providers::{Block, Message, Role};
use omnicode_sdk::compaction_core::*;

fn text(role: Role, text: &str) -> Message {
    Message {
        role,
        blocks: vec![Block::Text { text: text.into() }],
        origin: omnicode_providers::MessageOrigin::User,
    }
}

fn assistant_tool(call_id: &str) -> Message {
    Message {
        role: Role::Assistant,
        blocks: vec![Block::ToolCall {
            id: call_id.into(),
            name: "Read".into(),
            args: serde_json::json!({}),
        }],
        origin: omnicode_providers::MessageOrigin::User,
    }
}

fn tool_result(call_id: &str, text: &str) -> Message {
    Message {
        role: Role::Tool,
        blocks: vec![Block::ToolResult {
            call_id: call_id.into(),
            name: "Read".into(),
            content: text.into(),
            is_error: false,
        }],
        origin: omnicode_providers::MessageOrigin::User,
    }
}

#[test]
fn token_estimation_matches_old_formula() {
    assert_eq!(estimate_tokens("abcd"), 1);
    assert_eq!(estimate_tokens("abcde"), 2);
    assert_eq!(estimate_tokens("héllo"), 2); // 4 ascii → 1 + 1 non-ascii
}

fn test_strategy(max_size: u64) -> CompactionStrategy {
    CompactionStrategy::with_config(
        max_size,
        CompactionConfig {
            trigger_ratio: 0.85,
            block_ratio: 0.85,
            reserved_context_size: 0,
            max_recent_messages: 10,
            max_recent_user_messages: usize::MAX,
            max_recent_size_ratio: 0.2,
            min_overflow_reduction_ratio: 0.05,
            max_overflow_compaction_attempts: 3,
        },
    )
}

#[test]
fn keeps_oversized_trailing_user_message_as_recent() {
    let strategy = test_strategy(400);
    let messages = vec![
        text(Role::User, "old user"),
        text(Role::Assistant, "old assistant"),
        text(Role::User, &format!("pending user {}", "x".repeat(1200))),
    ];
    assert_eq!(strategy.compute_compact_count(&messages, false), 2);
}

#[test]
fn compacts_prefix_when_trailing_exchange_oversized() {
    let strategy = test_strategy(400);
    let messages = vec![
        text(Role::User, "old user"),
        text(Role::Assistant, "old assistant"),
        text(Role::User, "recent user"),
        text(
            Role::Assistant,
            &format!("recent assistant {}", "x".repeat(1200)),
        ),
    ];
    assert_eq!(strategy.compute_compact_count(&messages, false), 2);
}

#[test]
fn returns_zero_when_nothing_to_compact() {
    let strategy = test_strategy(400);
    assert_eq!(strategy.compute_compact_count(&[], false), 0);
    assert_eq!(
        strategy.compute_compact_count(&[text(Role::User, "only")], false),
        0
    );
    assert_eq!(
        strategy.compute_compact_count(
            &[
                text(Role::User, "a"),
                text(Role::User, "b"),
                text(Role::User, "c")
            ],
            false
        ),
        0
    );
}

#[test]
fn does_not_split_inside_parallel_tool_exchange() {
    let strategy = test_strategy(400);
    let messages = vec![
        text(Role::User, "old user"),
        text(Role::Assistant, "old assistant"),
        text(Role::User, "run both tools"),
        assistant_tool("call_a"),
        tool_result("call_a", "a"),
        tool_result("call_b", "b"),
        text(Role::User, "next prompt"),
    ];
    assert_eq!(strategy.compute_compact_count(&messages, false), 2);
    // Manual compaction takes everything up to the last splittable point.
    assert_eq!(strategy.compute_compact_count(&messages, true), 6);
}

#[test]
fn strategy_thresholds() {
    let strategy = CompactionStrategy::new(100_000);
    assert!(!strategy.should_compact(40_000));
    assert!(strategy.should_compact(85_000));
    assert!(strategy.should_block(85_000));
    // Reserved context: window 100k, used 50k + reserved 50k >= 100k.
    assert!(strategy.should_compact(50_000));
    assert_eq!(
        recent_context_token_budget(&ResolvedCompactionConfig::default(), 100_000),
        20_000
    );
    assert_eq!(
        recent_context_token_budget(&ResolvedCompactionConfig::default(), 0),
        30_000
    );
}
