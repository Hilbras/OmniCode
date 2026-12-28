//! Batch delegation, schema correction retry, group buckets and images tests (0019c).

mod agent_common;

use std::sync::Arc;

use agent_common::*;
use omnicode_tools::SubagentRequest;
use serde_json::json;

#[tokio::test]
async fn batch_schema_validation_retry_and_groups() {
    let port = Arc::new(FakeBatchPort::default());
    let ctx = context(port.clone());
    let result = tool()
        .execute(
            json!({
                "description": "batch schema retry",
                "tasks": [
                    {"goal": "goal one", "output_schema": schema(), "group": "team"},
                    {"goal": "goal two", "output_schema": schema(), "group": "team"},
                    {"goal": "goal three", "output_schema": schema(), "group": "solo"}
                ]
            }),
            &ctx,
        )
        .await;
    assert!(!result.is_error, "{}", result.content);
    let output = result.output.as_ref().expect("structured batch output");
    let results = output["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    assert_eq!(results[0]["task_index"], 0);
    assert_eq!(results[0]["agent_id"], "agent-1");
    assert_eq!(results[0]["schema_valid"], true);
    assert_eq!(results[0]["retries"], 1);
    assert_eq!(results[0]["raw_summary"], "not json");
    assert_eq!(results[0]["result"], "{\"ok\": true}");
    assert_eq!(results[1]["task_index"], 1);
    assert_eq!(results[1]["schema_valid"], true);
    assert_eq!(results[1]["retries"], 0);
    assert_eq!(results[2]["task_index"], 2);
    assert_eq!(results[2]["schema_valid"], false);
    assert_eq!(results[2]["retries"], 1);
    assert_eq!(results[2]["result"], "{\"ok\": \"still\"}");
    let groups = output["groups"].as_object().unwrap();
    assert_eq!(groups["team"].as_array().unwrap().len(), 2);
    assert_eq!(groups["solo"].as_array().unwrap().len(), 1);

    let requests = port.requests.lock().unwrap();
    // 3 initial spawns + one correction retry for task 0 and one for task 2.
    assert_eq!(requests.len(), 5, "{requests:?}");
    let retries: Vec<&SubagentRequest> = requests.iter().filter(|r| r.resume.is_some()).collect();
    assert_eq!(retries.len(), 2);
    assert!(retries.iter().all(|r| {
        r.subagent_type.is_none()
            && r.model.is_none()
            && !r.run_in_background
            && r.prompt
                .contains("rejected by the output contract validator")
            && r.prompt.contains("OUTPUT CONTRACT")
    }));
    assert!(
        retries
            .iter()
            .all(|r| r.description.split_whitespace().count() >= 3)
    );
    // Check the failed retry response was rejected (invalid schema).
    assert!(
        results[2]["schema_errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e.as_str().unwrap_or("").contains("$.ok"))
    );
    // Per-task description derivation is 3-5 words.
    for request in requests.iter().filter(|r| r.resume.is_none()) {
        let words = request.description.split_whitespace().count();
        assert!((3..=5).contains(&words), "{}", request.description);
        assert!(request.prompt.contains("OUTPUT CONTRACT"));
    }
}

#[tokio::test]
async fn batch_images_vision_gating_and_task_limits() {
    let port = Arc::new(FakeBatchPort::default());
    let mut ctx = context(port.clone());
    ctx.facts
        .insert("subagent_max_concurrent_children".into(), json!(2));
    let too_many = tool()
        .execute(
            json!({"tasks": [{"goal": "a"}, {"goal": "b"}, {"goal": "c"}]}),
            &ctx,
        )
        .await;
    assert!(too_many.is_error);
    assert!(
        too_many.content.contains("max_concurrent_children is 2"),
        "{}",
        too_many.content
    );

    let no_vision = tool()
        .execute(
            json!({"tasks": [{"goal": "look at image", "images": ["http://example.com/a.png"]}]}),
            &ctx,
        )
        .await;
    assert!(no_vision.is_error);
    assert!(
        no_vision.content.contains("vision"),
        "{}",
        no_vision.content
    );

    ctx.facts.insert("subagent_vision".into(), json!(true));
    let nine: Vec<String> = (0..9).map(|i| format!("http://x/{i}.png")).collect();
    let too_many_images = tool()
        .execute(json!({"tasks": [{"goal": "look", "images": nine}]}), &ctx)
        .await;
    assert!(too_many_images.is_error);
    assert!(
        too_many_images.content.contains("limit is 8"),
        "{}",
        too_many_images.content
    );

    let bad_scheme = tool()
        .execute(
            json!({"tasks": [{"goal": "look", "images": ["ftp://example.com/a.png"]}]}),
            &ctx,
        )
        .await;
    assert!(bad_scheme.is_error);
    assert!(
        bad_scheme
            .content
            .contains("local file path or http(s) URL"),
        "{}",
        bad_scheme.content
    );

    let ok = tool()
        .execute(
            json!({"tasks": [
                {"goal": "inspect screenshot clearly", "images": ["http://example.com/a.png"]},
                {"goal": "second task goal"}
            ]}),
            &ctx,
        )
        .await;
    assert!(!ok.is_error, "{}", ok.content);
    let requests = port.requests.lock().unwrap();
    let with_image = requests
        .iter()
        .find(|r| r.prompt.contains("inspect screenshot"))
        .unwrap();
    assert_eq!(with_image.images, vec!["http://example.com/a.png"]);
    assert!(with_image.prompt.contains("Attached images"));
}
