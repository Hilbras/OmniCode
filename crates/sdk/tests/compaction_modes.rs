//! Manual /compact parser + partial split/rejoin + preview tests (spec 0045b).

use omnicode_config::ResolvedCompactionConfig;
use omnicode_providers::{Block, Message};
use omnicode_sdk::compaction::request_tokens;
use omnicode_sdk::compaction_modes::{
    CompactRequest, DEFAULT_KEEP_LAST_EXCHANGES, MAX_KEEP_LAST_EXCHANGES, parse_compact_args,
    preview_from_history, rejoin_compressed_head_and_tail, split_history_for_partial_compact,
};

fn user(text: &str) -> Message {
    Message::user(text)
}

fn assistant(text: &str) -> Message {
    Message {
        role: omnicode_providers::Role::Assistant,
        blocks: vec![Block::Text { text: text.into() }],
        origin: omnicode_providers::MessageOrigin::User,
    }
}

#[test]
fn parser_modes_match_spec() {
    let plain = parse_compact_args("");
    assert_eq!(plain, CompactRequest::default());
    assert_eq!(plain.keep_last, DEFAULT_KEEP_LAST_EXCHANGES);
    assert!(!plain.preview && !plain.aggressive && !plain.partial);
    assert_eq!(plain.focus, None);

    let focus = parse_compact_args("keep the API notes");
    assert_eq!(focus.focus.as_deref(), Some("keep the API notes"));
    assert!(!focus.partial);

    let here = parse_compact_args("here");
    assert!(here.partial);
    assert_eq!(here.keep_last, DEFAULT_KEEP_LAST_EXCHANGES);
    assert_eq!(here.focus, None);

    let here_one = parse_compact_args("here 1 --preview");
    assert!(here_one.partial);
    assert!(here_one.preview);
    assert_eq!(here_one.keep_last, 1);

    let up_to_here = parse_compact_args("up to here 3 focus on tests");
    assert!(up_to_here.partial);
    assert_eq!(up_to_here.keep_last, 3);
    assert_eq!(up_to_here.focus.as_deref(), Some("focus on tests"));

    let aggressive = parse_compact_args("--aggressive --preview");
    assert!(aggressive.aggressive);
    assert!(aggressive.preview);
    assert!(!aggressive.partial);

    let dry_run = parse_compact_args("--dry-run keep the tests");
    assert!(dry_run.preview);
    assert_eq!(dry_run.focus.as_deref(), Some("keep the tests"));

    // N is clamped, not rejected; non-numeric tokens stay focus text.
    assert_eq!(
        parse_compact_args("here 9999").keep_last,
        MAX_KEEP_LAST_EXCHANGES
    );
    assert_eq!(parse_compact_args("here 0").keep_last, 1);
    let non_numeric = parse_compact_args("here chapter one");
    assert!(non_numeric.partial);
    assert_eq!(non_numeric.keep_last, DEFAULT_KEEP_LAST_EXCHANGES);
    assert_eq!(non_numeric.focus.as_deref(), Some("chapter one"));

    // Display selector for compaction blocks.
    assert_eq!(
        parse_compact_args("here 2 --aggressive keep tests").display_instruction(),
        Some("here 2 --aggressive keep tests".into())
    );
    assert_eq!(
        parse_compact_args("keep the API notes").display_instruction(),
        Some("keep the API notes".into())
    );
}

#[test]
fn partial_split_keeps_last_exchanges_and_rejoins_alternation() {
    let history = vec![
        user("q1"),
        assistant("a1"),
        user("q2"),
        assistant("a2"),
        user("q3"),
        assistant("a3"),
    ];
    let frozen = history.clone();
    let (head, tail) = split_history_for_partial_compact(&history, 1);
    assert_eq!(head.len(), 4);
    assert_eq!(tail.len(), 2);
    assert_eq!(tail[0].text(), "q3");
    assert_eq!(tail[1].text(), "a3");
    assert_eq!(history, frozen, "split must not mutate input");
    // Asking for more exchanges than present falls back to full compression.
    let (full_head, empty_tail) = split_history_for_partial_compact(&history, 10);
    assert_eq!(full_head.len(), 6);
    assert!(empty_tail.is_empty());

    // Rejoin merges a same-role seam (handoff ending user + tail starting user).
    let head_messages = vec![user("summary"), user("continuation")];
    let rejoined = rejoin_compressed_head_and_tail(head_messages, tail.clone());
    assert_eq!(rejoined.len(), 3);
    assert!(
        rejoined[1]
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>()
            .contains("q3")
    );
    assert_eq!(rejoined[2].text(), "a3");
}

#[test]
fn preview_reports_pruning_and_never_mutates_history() {
    let mut history = vec![user("start"), assistant("working")];
    let tool_call = Message {
        role: omnicode_providers::Role::Assistant,
        blocks: vec![Block::ToolCall {
            id: "c1".into(),
            name: "Read".into(),
            args: serde_json::json!({"path": "big.txt"}),
        }],
        origin: omnicode_providers::MessageOrigin::User,
    };
    let big = format!("first line\n{}", "payload ".repeat(2_000));
    let tool_result = Message {
        role: omnicode_providers::Role::Tool,
        blocks: vec![Block::ToolResult {
            call_id: "c1".into(),
            name: "Read".into(),
            content: big.clone(),
            is_error: false,
        }],
        origin: omnicode_providers::MessageOrigin::User,
    };
    history.push(tool_call);
    history.push(tool_result);
    history.push(user("second question"));
    history.push(assistant("second answer"));
    let frozen = history.clone();
    let resolved = ResolvedCompactionConfig {
        protect_first: 1,
        protect_last: 2,
        ..Default::default()
    };

    let preview = preview_from_history(&history, &parse_compact_args("--preview"), &resolved, 0);
    assert_eq!(preview.total_messages, 6);
    assert_eq!(preview.head_messages, 6);
    assert_eq!(preview.tail_messages, 0);
    assert!(preview.pruned_tool_results >= 1);
    assert!(preview.tokens_after_prune < preview.tokens_before);
    assert_eq!(history, frozen, "preview must not mutate history");
    let text = preview.render();
    assert!(text.contains("Preview — no changes made."), "{text}");
    assert!(text.contains("Would compress 6 of 6 message(s)"), "{text}");
    assert!(text.contains("would prune 1 old tool result(s)"), "{text}");
    assert!(
        text.contains("Run the command again without --preview to apply."),
        "{text}"
    );
    assert_eq!(preview.tokens_before, request_tokens(&history));

    // Partial + focus + aggressive preview.
    let partial = preview_from_history(
        &history,
        &parse_compact_args("here 1 --aggressive --preview focus tests"),
        &resolved,
        100,
    );
    assert!(partial.partial_effective);
    assert_eq!(partial.head_messages, 4);
    assert_eq!(partial.tail_messages, 2);
    assert!(partial.aggressive);
    let text = partial.render();
    assert!(
        text.contains("Boundary: keeping the last 1 exchange(s) (2 message(s)) verbatim."),
        "{text}"
    );
    assert!(text.contains("Focus topic: \"focus tests\""), "{text}");
    assert!(text.contains("Aggressive mode:"), "{text}");
}
