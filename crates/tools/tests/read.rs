//! Read acceptance matrix (spec 0021a): forward/tail/negative offsets, columns,
//! fragments + Next Read, caps, UTF-16/lossy/lossy budget, sensitive refusals.

use std::sync::Arc;

use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::{Registry, Scheduler, builtins};
use serde_json::{Value, json};

fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

async fn read(
    sched: &Scheduler,
    registry: &Arc<Registry>,
    ctx: &ToolContext,
    args: Value,
) -> omnicode_tools::ToolResult {
    sched
        .run_one(
            registry,
            &CallRequest {
                call_id: "r".into(),
                name: "Read".into(),
                args,
            },
            ctx,
        )
        .await
}

fn extract_next_read(output: &str) -> Option<Value> {
    let start = output.find("Next Read: ")? + "Next Read: ".len();
    let rest = &output[start..];
    let end = rest.find("</system>")?;
    let slice = rest[..end].trim();
    // The Next Read JSON is the first object in the status text.
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (idx, ch) in slice.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return serde_json::from_str(&slice[..=idx]).ok();
                }
            }
            _ => {}
        }
    }
    None
}

#[tokio::test]
async fn read_forward_tail_negative_and_empty_ranges() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "one\ntwo\nthree\nfour\n").unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let all = read(&sched, &registry, &ctx, json!({"path": "a.txt"})).await;
    assert!(!all.is_error && !all.truncated, "{}", all.content);
    for needle in [
        "1\tone",
        "2\ttwo",
        "3\tthree",
        "4\tfour",
        "4 lines read from file starting from line 1.",
        "Total lines in file: 4.",
        "Requested range complete.",
        "End of file reached.",
    ] {
        assert!(
            all.content.contains(needle),
            "missing {needle}\n{}",
            all.content
        );
    }
    assert!(!all.content.contains("5\t"), "no phantom trailing line");

    let window = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "a.txt", "line_offset": 2, "n_lines": 2}),
    )
    .await;
    assert!(!window.is_error);
    assert!(window.content.contains("2\ttwo"), "{}", window.content);
    assert!(window.content.contains("3\tthree"), "{}", window.content);
    assert!(!window.content.contains("1\tone"), "{}", window.content);
    assert!(!window.content.contains("4\tfour"), "{}", window.content);
    assert!(window.content.contains("Requested range complete."));

    let tail = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "a.txt", "line_offset": -2}),
    )
    .await;
    assert!(!tail.is_error);
    assert!(tail.content.contains("3\tthree"), "{}", tail.content);
    assert!(tail.content.contains("4\tfour"), "{}", tail.content);
    assert!(!tail.content.contains("2\ttwo"), "{}", tail.content);
    assert!(tail.content.contains("End of file reached."));

    let past = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "a.txt", "line_offset": 10}),
    )
    .await;
    assert!(!past.is_error, "{}", past.content);
    assert!(
        past.content.contains("No lines read from file."),
        "{}",
        past.content
    );
    assert!(
        past.content.contains("End of file reached."),
        "{}",
        past.content
    );

    let zero = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "a.txt", "line_offset": 0}),
    )
    .await;
    assert!(
        zero.is_error && zero.content.contains("non-zero"),
        "{}",
        zero.content
    );
    let tail_col = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "a.txt", "line_offset": -2, "column_offset": 1}),
    )
    .await;
    assert!(
        tail_col.is_error && tail_col.content.contains("forward reads"),
        "{}",
        tail_col.content
    );
}

#[tokio::test]
async fn read_column_offset_fragment_loop_and_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let long = format!("0123456789{}END", "x".repeat(400));
    std::fs::write(dir.path().join("long.txt"), format!("{long}\n")).unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let col = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "long.txt", "column_offset": 5, "max_chars": 1000}),
    )
    .await;
    assert!(!col.is_error && !col.truncated, "{}", col.content);
    assert!(col.content.contains("1\t56789xxxx"), "{}", col.content);
    assert!(
        col.content.contains("Line 1 fragment: columns [5, "),
        "{}",
        col.content
    );
    assert!(col.content.contains("Line complete."));

    let past = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "long.txt", "column_offset": 9999}),
    )
    .await;
    assert!(
        past.is_error && past.content.contains("past the end"),
        "{}",
        past.content
    );

    // Follow Next Read fragments until the whole source line is reconstructed.
    let mut args = json!({"path": "long.txt", "max_chars": 500});
    let mut reconstructed = String::new();
    let mut fragments = 0;
    loop {
        let result = read(&sched, &registry, &ctx, args).await;
        assert!(!result.is_error, "{}", result.content);
        assert!(
            result.content.chars().count() <= 500,
            "page exceeds budget: {} chars",
            result.content.chars().count()
        );
        let content = result.content.split("\n<system>").next().unwrap();
        let body = content.strip_prefix("1\t").unwrap_or(content);
        reconstructed.push_str(body);
        fragments += 1;
        if !result.truncated {
            break;
        }
        let next = extract_next_read(&result.content).expect("Next Read args");
        assert_eq!(next["path"], "long.txt");
        assert_eq!(next["line_offset"], 1);
        assert!(next["column_offset"].as_u64().is_some(), "{next}");
        args = json!({
            "path": next["path"],
            "line_offset": next["line_offset"],
            "column_offset": next["column_offset"],
            "max_chars": next["max_chars"],
        });
        assert!(fragments < 12, "fragment loop did not converge");
    }
    assert_eq!(reconstructed, long);
    assert!(fragments >= 2);
}
