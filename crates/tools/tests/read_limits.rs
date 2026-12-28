//! Read caps, tiny budgets, UTF-16/lossy decoding, tail pagination and
//! sensitive/missing refusals (spec 0021a).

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
async fn read_tail_budget_returns_newest_complete_lines_then_next_read() {
    let dir = tempfile::tempdir().unwrap();
    let lines: Vec<String> = (1..=40)
        .map(|n| format!("line-{n:03}-{}", "y".repeat(10)))
        .collect();
    std::fs::write(dir.path().join("tail.txt"), lines.join("\n") + "\n").unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let first = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "tail.txt", "line_offset": -40, "max_chars": 600}),
    )
    .await;
    assert!(!first.is_error && first.truncated, "{}", first.content);
    assert!(first.content.chars().count() <= 600, "{}", first.content);
    assert!(first.content.contains("40\tline-040"), "{}", first.content);
    assert!(!first.content.contains("1\tline-001"), "{}", first.content);
    let next = extract_next_read(&first.content).expect("Next Read args");
    assert_eq!(next["line_offset"], 1, "{next}");
    assert!(next["n_lines"].as_u64().unwrap() > 0, "{next}");

    // Follow the earlier-range Next Read (forward) and verify it pages the
    // omitted older lines without duplicates.
    let second = read(
        &sched,
        &registry,
        &ctx,
        json!({
            "path": "tail.txt",
            "line_offset": next["line_offset"],
            "n_lines": next["n_lines"],
            "max_chars": next["max_chars"],
        }),
    )
    .await;
    assert!(!second.is_error, "{}", second.content);
    assert!(second.content.contains("1\tline-001"), "{}", second.content);
    assert!(
        !second.content.contains("40\tline-040"),
        "{}",
        second.content
    );

    // A single newest line too long for the tail budget yields a forward
    // Next Read instead of a silent empty page.
    std::fs::write(
        dir.path().join("huge.txt"),
        format!("{}\n", "z".repeat(2000)),
    )
    .unwrap();
    let huge = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "huge.txt", "line_offset": -1, "max_chars": 500}),
    )
    .await;
    assert!(huge.is_error && huge.truncated, "{}", huge.content);
    assert!(
        huge.content.contains("No complete line fits"),
        "{}",
        huge.content
    );
    let next = extract_next_read(&huge.content).expect("forward Next Read args");
    assert_eq!(next["line_offset"], 1, "{next}");
    let follow = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "huge.txt", "line_offset": 1, "max_chars": 500}),
    )
    .await;
    assert!(!follow.is_error && follow.truncated, "{}", follow.content);
    assert!(
        extract_next_read(&follow.content).is_some(),
        "{}",
        follow.content
    );
}

#[tokio::test]
async fn read_caps_tiny_budget_utf16_and_lossy() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "alpha\nbeta\n").unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let capped = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "a.txt", "max_chars": 600_000}),
    )
    .await;
    assert!(!capped.is_error, "{}", capped.content);
    assert!(
        capped
            .content
            .contains("Requested max_chars=600000 was capped"),
        "{}",
        capped.content
    );
    assert!(
        capped.content.contains("Effective max_chars: 500000."),
        "{}",
        capped.content
    );

    let tiny = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "a.txt", "max_chars": 10}),
    )
    .await;
    assert!(
        tiny.is_error && tiny.content.contains("too small"),
        "{}",
        tiny.content
    );

    // UTF-16 LE with BOM.
    let mut le = vec![0xFF, 0xFE];
    for unit in "alpha\nbeta\n".encode_utf16() {
        le.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(dir.path().join("le.txt"), &le).unwrap();
    let le_res = read(&sched, &registry, &ctx, json!({"path": "le.txt"})).await;
    assert!(!le_res.is_error, "{}", le_res.content);
    assert!(le_res.content.contains("1\talpha"), "{}", le_res.content);
    assert!(le_res.content.contains("2\tbeta"), "{}", le_res.content);
    assert!(
        le_res.content.contains("Detected file encoding: UTF-16 LE"),
        "{}",
        le_res.content
    );
    assert!(
        le_res.content.contains("transcoded to UTF-8"),
        "{}",
        le_res.content
    );

    // UTF-16 BE without BOM (NUL pattern detection).
    let mut be = Vec::new();
    for unit in "hi\nbye\n".encode_utf16() {
        be.extend_from_slice(&unit.to_be_bytes());
    }
    std::fs::write(dir.path().join("be.txt"), &be).unwrap();
    let be_res = read(&sched, &registry, &ctx, json!({"path": "be.txt"})).await;
    assert!(!be_res.is_error, "{}", be_res.content);
    assert!(be_res.content.contains("1\thi"), "{}", be_res.content);
    assert!(
        be_res.content.contains("Detected file encoding: UTF-16 BE"),
        "{}",
        be_res.content
    );

    // Lossy UTF-16 LE: unpaired surrogate + warning counted in max_chars.
    let lossy = [0xFF, 0xFE, b'a', 0x00, 0x00, 0xD8, b'b', 0x00, b'\n', 0x00];
    std::fs::write(dir.path().join("lossy.txt"), lossy).unwrap();
    let lossy_res = read(
        &sched,
        &registry,
        &ctx,
        json!({"path": "lossy.txt", "max_chars": 700}),
    )
    .await;
    assert!(!lossy_res.is_error, "{}", lossy_res.content);
    assert!(
        lossy_res.content.contains("Lossy UTF-16 decoding"),
        "{}",
        lossy_res.content
    );
    assert!(
        lossy_res.content.chars().count() <= 700,
        "{}",
        lossy_res.content
    );

    // Invalid UTF-8 and binary NUL are refused.
    std::fs::write(dir.path().join("bad.bin"), [0xC3, 0x28, 0xFF]).unwrap();
    let bad = read(&sched, &registry, &ctx, json!({"path": "bad.bin"})).await;
    assert!(
        bad.is_error && bad.content.contains("not valid UTF-8"),
        "{}",
        bad.content
    );
    std::fs::write(dir.path().join("nul.bin"), b"a\0b").unwrap();
    let nul = read(&sched, &registry, &ctx, json!({"path": "nul.bin"})).await;
    assert!(
        nul.is_error && nul.content.contains("not readable"),
        "{}",
        nul.content
    );
}

#[tokio::test]
async fn read_sensitive_missing_directory_and_never_generic_limited() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(".env"), "SECRET=1\n").unwrap();
    std::fs::write(dir.path().join(".env.example"), "KEY=\n").unwrap();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    std::fs::write(dir.path().join(".git/config"), "[core]\n").unwrap();
    std::fs::write(dir.path().join("key.pem"), "pem").unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let registry = registry.clone();
    let ctx = ToolContext::new(dir.path());

    for blocked in [".env", ".git/config", "key.pem"] {
        let res = read(&sched, &registry, &ctx, json!({"path": blocked})).await;
        assert!(res.is_error, "{blocked} should be refused");
        assert!(
            res.content.contains("sensitive-file pattern"),
            "{}",
            res.content
        );
    }
    let example = read(&sched, &registry, &ctx, json!({"path": ".env.example"})).await;
    assert!(!example.is_error, "{}", example.content);

    let missing = read(&sched, &registry, &ctx, json!({"path": "nope.txt"})).await;
    assert!(
        missing.is_error && missing.content.contains("does not exist"),
        "{}",
        missing.content
    );
    let directory = read(&sched, &registry, &ctx, json!({"path": "."})).await;
    assert!(
        directory.is_error && directory.content.contains("not a file"),
        "{}",
        directory.content
    );

    // Read's own max_chars cap is never re-truncated by the generic limit.
    let meta = registry.resolve("Read").unwrap().meta.clone();
    assert!(
        meta.max_output_bytes.unwrap() >= 500_000,
        "generic limit would double-truncate Read"
    );
}
