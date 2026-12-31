//! Paged transcript/events routes and async prompt/steer/cancel/queue routes.

mod common;

use std::time::Duration;

use common::{
    HttpRequest, assert_error, assert_ok, client_request, create_session, exchange,
    post_client_json, send, start_daemon,
};
use serde_json::json;

#[tokio::test]
async fn messages_and_events_are_paged_with_cursors() {
    let td = start_daemon().await;
    let token = td.token();
    let id = create_session(&td, token, "Paged").await;

    for text in ["hello", "second"] {
        let response = post_client_json(
            &td,
            &format!("/api/v1/sessions/{id}/prompt"),
            token,
            "cli-1",
            &json!({ "text": text, "wait": true }),
        )
        .await;
        let data = assert_ok(&response, 200);
        assert_eq!(data["turn"]["session_id"], id.as_str());
    }

    let messages = assert_ok(
        &send(
            &td,
            client_request(
                "GET",
                &format!("/api/v1/sessions/{id}/messages"),
                token,
                "cli-1",
            ),
        )
        .await,
        200,
    );
    let entries = messages["entries"].as_array().expect("entries");
    let user_texts: Vec<&str> = entries
        .iter()
        .filter(|entry| entry["role"] == "user")
        .filter_map(|entry| entry["text"].as_str())
        .collect();
    assert_eq!(user_texts, vec!["hello", "second"]);
    assert_eq!(messages["has_more"], false);
    let last_seq = messages["last_seq"].as_u64().expect("last_seq");
    assert!(last_seq >= 3, "last_seq {last_seq}");
    let next_after = messages["next_after"].as_u64().expect("next_after");
    assert!(next_after > 0);

    // Paged transcript: limit 1 yields has_more and next_after cursor.
    let page1 = assert_ok(
        &send(
            &td,
            client_request(
                "GET",
                &format!("/api/v1/sessions/{id}/messages?after_seq=0&limit=1"),
                token,
                "cli-1",
            ),
        )
        .await,
        200,
    );
    assert_eq!(page1["entries"].as_array().unwrap().len(), 1);
    assert_eq!(page1["has_more"], true);
    let cursor = page1["next_after"].as_u64().expect("cursor");
    let page2 = assert_ok(
        &send(
            &td,
            client_request(
                "GET",
                &format!("/api/v1/sessions/{id}/transcript?after_seq={cursor}&limit=10"),
                token,
                "cli-1",
            ),
        )
        .await,
        200,
    );
    assert_eq!(page2["entries"].as_array().unwrap().len(), 1);
    assert_eq!(page2["entries"][0]["text"], "second");
    assert_eq!(page2["has_more"], false);

    // Raw events cursor + kinds filter.
    let first = assert_ok(
        &send(
            &td,
            client_request(
                "GET",
                &format!("/api/v1/sessions/{id}/events?after=0&limit=1"),
                token,
                "cli-1",
            ),
        )
        .await,
        200,
    );
    assert_eq!(first["events"].as_array().unwrap().len(), 1);
    assert_eq!(first["events"][0]["kind"], "session_created");
    assert_eq!(first["has_more"], true);
    assert_eq!(first["next_after"], first["events"][0]["seq"]);

    let prompts = assert_ok(
        &send(
            &td,
            client_request(
                "GET",
                &format!("/api/v1/sessions/{id}/events?after=0&kinds=prompt_submitted"),
                token,
                "cli-1",
            ),
        )
        .await,
        200,
    );
    assert_eq!(prompts["events"].as_array().unwrap().len(), 2);
    assert!(
        prompts["events"]
            .as_array()
            .unwrap()
            .iter()
            .all(|event| event["kind"] == "prompt_submitted")
    );

    // Invalid pagination queries return structured errors.
    let zero = send(
        &td,
        client_request(
            "GET",
            &format!("/api/v1/sessions/{id}/messages?limit=0"),
            token,
            "cli-1",
        ),
    )
    .await;
    assert_error(&zero, 400, "invalid_request");
    let bad_query = send(
        &td,
        client_request(
            "GET",
            &format!("/api/v1/sessions/{id}/events?bogus=1"),
            token,
            "cli-1",
        ),
    )
    .await;
    assert_error(&bad_query, 400, "invalid_request");
}

#[tokio::test]
async fn prompt_async_queue_steer_cancel_and_grant_checks() {
    let td = start_daemon().await;
    let token = td.token();
    let id = create_session(&td, token, "Prompts").await;

    // Read grant can read but cannot mutate.
    let (exchange_response, cookie) = exchange(&td, token, Some("read")).await;
    assert_ok(&exchange_response, 200);
    assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}")).cookie(&cookie),
        )
        .await,
        200,
    );
    let denied_create = send(
        &td,
        HttpRequest::new("POST", "/api/v1/sessions")
            .cookie(&cookie)
            .header("content-type", "application/json")
            .raw_body(b"{\"title\":\"no\"}".to_vec()),
    )
    .await;
    assert_error(&denied_create, 403, "forbidden_grant");
    let denied_prompt = send(
        &td,
        HttpRequest::new("POST", &format!("/api/v1/sessions/{id}/prompt"))
            .cookie(&cookie)
            .header("content-type", "application/json")
            .raw_body(serde_json::to_vec(&json!({ "text": "no" })).unwrap()),
    )
    .await;
    assert_error(&denied_prompt, 403, "forbidden_grant");

    // Steer without an active turn conflicts; empty text is invalid.
    let steer = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/steer"),
        token,
        "cli-1",
        &json!({ "text": "steer" }),
    )
    .await;
    assert_error(&steer, 409, "conflict");
    let empty = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/prompt"),
        token,
        "cli-1",
        &json!({ "text": "  ", "wait": true }),
    )
    .await;
    assert_error(&empty, 400, "invalid_request");

    // Cancel records a durable note event.
    let cancel = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/cancel"),
        token,
        "cli-1",
        &json!({}),
    )
    .await;
    let event = assert_ok(&cancel, 200)["event"].clone();
    assert_eq!(event["kind"], "note");
    assert_eq!(event["payload"]["cancel_requested"], true);

    // Queue admission is durable and idempotent by item id.
    let first = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/queue"),
        token,
        "cli-1",
        &json!({ "text": "queued", "item_id": "q-1" }),
    )
    .await;
    let admission = assert_ok(&first, 200)["admission"].clone();
    assert_eq!(admission["duplicate"], false);
    assert_eq!(admission["wake"], true);
    assert_eq!(admission["item"]["kind"], "queue");
    assert_eq!(admission["item"]["text"], "queued");
    assert_eq!(admission["enqueued_event"]["kind"], "inbox_enqueued");
    let second = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/queue"),
        token,
        "cli-1",
        &json!({ "text": "queued", "item_id": "q-1" }),
    )
    .await;
    let admission = assert_ok(&second, 200)["admission"].clone();
    assert_eq!(admission["duplicate"], true);
    assert!(admission["enqueued_event"].is_null());
    let invalid = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/queue"),
        token,
        "cli-1",
        &json!({ "text": "queued", "item_id": "../bad" }),
    )
    .await;
    assert_error(&invalid, 400, "invalid_request");

    // Async prompt returns 202 and records events in the background.
    let before = {
        let events = assert_ok(
            &send(
                &td,
                client_request(
                    "GET",
                    &format!("/api/v1/sessions/{id}/events?kinds=prompt_submitted"),
                    token,
                    "cli-1",
                ),
            )
            .await,
            200,
        );
        events["events"].as_array().unwrap().len()
    };
    let accepted = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/prompt"),
        token,
        "cli-1",
        &json!({ "text": "fast", "wait": false }),
    )
    .await;
    let data = assert_ok(&accepted, 202);
    assert_eq!(data["accepted"], true);
    assert_eq!(data["session_id"], id.as_str());
    let mut observed = false;
    for _ in 0..100 {
        let events = assert_ok(
            &send(
                &td,
                client_request(
                    "GET",
                    &format!("/api/v1/sessions/{id}/events?kinds=prompt_submitted"),
                    token,
                    "cli-1",
                ),
            )
            .await,
            200,
        );
        if events["events"].as_array().unwrap().len() > before {
            observed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(observed, "async prompt event was not recorded");
}
