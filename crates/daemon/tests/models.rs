//! Response models are the OpenAPI schema source; every typed model must
//! deserialize the live response of its route (spec 0025c R32, 0025d R41).

mod common;

use common::{
    HttpRequest, HttpResponse, assert_ok, client_request, post_client_json, send, start_daemon,
};
use omnicode_daemon::models::*;
use serde::de::DeserializeOwned;
use serde_json::json;

fn model<T: DeserializeOwned>(response: &HttpResponse, status: u16, what: &str) -> T {
    let data = assert_ok(response, status);
    serde_json::from_value::<T>(data.clone())
        .unwrap_or_else(|error| panic!("{what} drifted from its model: {error}\n{data}"))
}

/// Every typed response model deserializes the live response of its route.
#[tokio::test]
async fn typed_response_models_match_live_responses() {
    let td = start_daemon().await;
    let token = td.token();
    macro_rules! get {
        ($path:expr) => {
            send(&td, HttpRequest::new("GET", &$path).bearer(token)).await
        };
    }

    let _: Health = model(
        &send(&td, HttpRequest::new("GET", "/healthz")).await,
        200,
        "health",
    );
    let _: Version = model(&get!("/api/v1/version"), 200, "version");
    let _: Meta = model(&get!("/api/v1/meta"), 200, "meta");
    let _: MetaV2 = model(&get!("/api/v2/meta"), 200, "v2 meta");
    let _: SessionAuth = model(&get!("/api/v1/auth/session"), 200, "auth session");
    let exchange = post_client_json(
        &td,
        "/api/v1/auth/exchange",
        token,
        "web",
        &json!({ "token": token }),
    )
    .await;
    let _: ExchangeResponse = model(&exchange, 200, "exchange");

    let created = post_client_json(
        &td,
        "/api/v1/sessions",
        token,
        "web",
        &json!({ "title": "Models" }),
    )
    .await;
    let id = model::<SessionResponse>(&created, 201, "create session")
        .session
        .meta
        .id;
    let path = format!("/api/v1/sessions/{id}");
    let _: SessionResponse = model(&get!(path), 200, "get session");
    let _: SessionListResponse = model(&get!("/api/v1/sessions"), 200, "list sessions");
    let _: SessionListResponse = model(&get!("/api/v2/sessions"), 200, "v2 sessions");
    let patched =
        client_request("PATCH", &path, token, "web").json_body(&json!({ "title": "Renamed" }));
    let _: SessionResponse = model(&send(&td, patched).await, 200, "patch");

    let _: ApprovalsResponse = model(&get!("/api/v1/approvals"), 200, "approvals");
    let _: QuestionsResponse = model(&get!("/api/v1/questions"), 200, "questions");
    let ticket = send(
        &td,
        client_request("POST", "/api/v1/ws/ticket", token, "web"),
    )
    .await;
    let _: TicketResponse = model(&ticket, 200, "ws ticket");

    let messages = get!(format!("{path}/messages"));
    let _: MessagesResponse = model(&messages, 200, "messages");
    let events = get!(format!("{path}/events"));
    let _: EventsResponse = model(&events, 200, "events");
    let export = get!(format!("{path}/export"));
    let _: ExportResponse = model(&export, 200, "export");

    let queue = post_client_json(
        &td,
        &format!("{path}/queue"),
        token,
        "web",
        &json!({ "text": "later", "item_id": "m-1" }),
    )
    .await;
    let _: QueueResponse = model(&queue, 200, "queue");
    let lease = send(
        &td,
        client_request("POST", &format!("{path}/lease"), token, "web"),
    )
    .await;
    let _: LeaseResponse = model(&lease, 200, "lease");
    let released = send(
        &td,
        client_request("DELETE", &format!("{path}/lease"), token, "web"),
    )
    .await;
    let _: ReleaseResponse = model(&released, 200, "release");
    let cancel = send(
        &td,
        client_request("POST", &format!("{path}/cancel"), token, "web"),
    )
    .await;
    let _: EventResponse = model(&cancel, 200, "cancel");
    let prompt = post_client_json(
        &td,
        &format!("{path}/prompt"),
        token,
        "web",
        &json!({ "text": "hi" }),
    )
    .await;
    let _: PromptAccepted = model(&prompt, 202, "prompt accepted");
    // That turn runs in the background; the synchronous prompt below would
    // conflict with it (409 session_busy), so wait for the same flag the
    // conflict check reads.
    for _ in 0..200 {
        let view: SessionResponse = model(&get!(path), 200, "session while prompting");
        if !view.session.prompt_running {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let sync = post_client_json(
        &td,
        &format!("{path}/prompt"),
        token,
        "web",
        &json!({ "text": "hi", "wait": true }),
    )
    .await;
    let _: PromptTurn = model(&sync, 200, "prompt turn");
    let archived = send(
        &td,
        client_request("POST", &format!("{path}/archive"), token, "web"),
    )
    .await;
    let _: SessionEventResponse = model(&archived, 200, "archive");
    let restored = send(
        &td,
        client_request("POST", &format!("{path}/restore"), token, "web"),
    )
    .await;
    let _: SessionEventResponse = model(&restored, 200, "restore");
    let fork = post_client_json(
        &td,
        &format!("{path}/fork"),
        token,
        "web",
        &json!({ "at_seq": 1 }),
    )
    .await;
    let _: SessionResponse = model(&fork, 200, "fork");
}

/// Settings, provider, skill, tool and MCP models against live responses.
#[tokio::test]
async fn settings_models_match_live_responses() {
    let td = start_daemon().await;
    let token = td.token();
    let get = |path: &str| HttpRequest::new("GET", path).bearer(token);

    let _: ConfigResponse = model(&send(&td, get("/api/v1/config")).await, 200, "config");
    let _: ProvidersResponse = model(&send(&td, get("/api/v1/providers")).await, 200, "providers");
    let _: ModelsCatalog = model(&send(&td, get("/api/v1/models")).await, 200, "models");
    let _: DiscoveredModels = model(
        &send(&td, get("/api/v1/providers/anthropic/models")).await,
        200,
        "known models",
    );
    let added = send(
        &td,
        client_request("POST", "/api/v1/providers", token, "web")
            .header("content-type", "application/json")
            .raw_body(
                serde_json::to_vec(&json!({
                    "id": "acme",
                    "base_url": "https://api.acme.test/v1",
                    "models": ["a-1"],
                }))
                .unwrap(),
            ),
    )
    .await;
    let _: ProviderView = model(&added, 200, "add provider");
    let checked = send(
        &td,
        client_request("POST", "/api/v1/providers/acme/check", token, "web")
            .header("content-type", "application/json")
            .raw_body(b"{}".to_vec()),
    )
    .await;
    let _: ProviderCheck = model(&checked, 200, "provider check");
    let _: DiscoveredModels = model(
        &send(&td, get("/api/v1/providers/acme/models")).await,
        200,
        "provider models",
    );
    let patched = send(
        &td,
        client_request("PATCH", "/api/v1/providers/acme", token, "web")
            .header("content-type", "application/json")
            .raw_body(b"{\"models\":[\"a-2\"]}".to_vec()),
    )
    .await;
    let _: ProviderView = model(&patched, 200, "patch provider");
    let removed = send(
        &td,
        client_request("DELETE", "/api/v1/providers/acme", token, "web"),
    )
    .await;
    let _: DeletedResponse = model(&removed, 200, "remove provider");

    let _: SkillsResponse = model(&send(&td, get("/api/v1/skills")).await, 200, "skills");
    let skill_dir = td.home_dir().join("skills").join("demo");
    std::fs::create_dir_all(&skill_dir).expect("skill dir");
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: demo\ndescription: Demo\n---\nBody.\n",
    )
    .expect("skill");
    let _: SkillDetail = model(
        &send(&td, get("/api/v1/skills/demo")).await,
        200,
        "skill detail",
    );
    let activated = send(
        &td,
        client_request("POST", "/api/v1/skills/demo/activate", token, "web")
            .header("content-type", "application/json")
            .raw_body(b"{\"args\":\"\"}".to_vec()),
    )
    .await;
    let _: SkillActivation = model(&activated, 200, "skill activation");
    let _: ToolsResponse = model(&send(&td, get("/api/v1/tools")).await, 200, "tools");

    let _: McpServersResponse = model(&send(&td, get("/api/v2/mcp")).await, 200, "mcp servers");
    let mcp_added = send(
        &td,
        client_request("POST", "/api/v2/mcp", token, "web")
            .header("content-type", "application/json")
            .raw_body(
                serde_json::to_vec(&json!({
                    "name": "remote",
                    "config": { "url": "https://mcp.example.test/mcp", "auth": "oauth" },
                }))
                .unwrap(),
            ),
    )
    .await;
    let _: McpServerView = model(&mcp_added, 200, "add mcp");
    let mcp_patched = send(
        &td,
        client_request("PATCH", "/api/v2/mcp/remote", token, "web")
            .header("content-type", "application/json")
            .raw_body(b"{\"enabled\":false}".to_vec()),
    )
    .await;
    let _: McpServerView = model(&mcp_patched, 200, "patch mcp");
    let _: McpAuthStatus = model(
        &send(&td, get("/api/v2/mcp/remote/auth")).await,
        200,
        "mcp auth status",
    );
    let _: McpAuthStatus = model(
        &send(
            &td,
            client_request("DELETE", "/api/v2/mcp/remote/auth", token, "web"),
        )
        .await,
        200,
        "mcp auth revoke",
    );
    let tested = send(
        &td,
        client_request("POST", "/api/v2/mcp/remote/test", token, "web"),
    )
    .await;
    let _: McpTestResult = model(&tested, 200, "mcp test");
    let mcp_removed = send(
        &td,
        client_request("DELETE", "/api/v2/mcp/remote", token, "web"),
    )
    .await;
    let _: McpDeletedResponse = model(&mcp_removed, 200, "remove mcp");
}
