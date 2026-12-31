//! Skills and tools routes (spec 0025d R38–R39): the catalog for a working
//! directory, activation rendering and the builtin tool catalog.

mod common;

use common::{
    HttpRequest, assert_error, assert_ok, client_request, exchange, post_client_json, send,
    start_daemon,
};
use serde_json::json;

fn write_skill(root: &std::path::Path, dir: &str, name: &str, body: &str) {
    let dir = root.join(dir);
    std::fs::create_dir_all(&dir).expect("skill dir");
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Demo skill\n---\n{body}\n"),
    )
    .expect("SKILL.md");
}

#[tokio::test]
async fn skills_catalog_detail_activation_and_grants() {
    let td = start_daemon().await;
    let token = td.token();
    write_skill(
        &td.home_dir().join("skills"),
        "demo",
        "demo",
        "# Demo\nDo the demo.",
    );

    let listed = assert_ok(
        &send(&td, client_request("GET", "/api/v1/skills", token, "web")).await,
        200,
    );
    let skills = listed["skills"].as_array().expect("skills");
    let demo = skills
        .iter()
        .find(|skill| skill["name"] == "demo")
        .expect("demo listed");
    assert_eq!(demo["source"], "user");
    assert_eq!(demo["trust"], "trusted");
    assert_eq!(demo["description"], "Demo skill");
    assert_eq!(demo["disable_model_invocation"], false);
    assert_eq!(listed["cwd"], td.home_dir().display().to_string().as_str());

    let detail = assert_ok(
        &send(
            &td,
            client_request("GET", "/api/v1/skills/demo", token, "web"),
        )
        .await,
        200,
    );
    assert_eq!(detail["skill"]["name"], "demo");
    assert!(detail["body"].as_str().unwrap().contains("Do the demo."));

    let missing = send(
        &td,
        client_request("GET", "/api/v1/skills/nope", token, "web"),
    )
    .await;
    assert_error(&missing, 404, "not_found");
    let unknown_activate = post_client_json(
        &td,
        "/api/v1/skills/nope/activate",
        token,
        "web",
        &json!({ "args": "" }),
    )
    .await;
    assert_error(&unknown_activate, 404, "not_found");

    let activation = assert_ok(
        &post_client_json(
            &td,
            "/api/v1/skills/demo/activate",
            token,
            "web",
            &json!({ "args": "--flag" }),
        )
        .await,
        200,
    );
    assert_eq!(activation["activation"]["kind"], "skill_activated");
    assert_eq!(activation["activation"]["skill_name"], "demo");
    assert_eq!(activation["activation"]["trigger"], "user-slash");
    assert_eq!(activation["activation"]["skill_args"], "--flag");
    assert!(
        activation["text"]
            .as_str()
            .unwrap()
            .contains("Do the demo.")
    );

    // The query form selects another working directory (project roots).
    let project = tempfile::tempdir().expect("project");
    write_skill(
        &project.path().join(".agents"),
        "skills/proj-skill",
        "proj-skill",
        "Project body.",
    );
    let queried = assert_ok(
        &send(
            &td,
            client_request(
                "GET",
                &format!("/api/v1/skills?cwd={}", project.path().display()),
                token,
                "web",
            ),
        )
        .await,
        200,
    );
    let names: Vec<&str> = queried["skills"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|skill| skill["name"].as_str())
        .collect();
    assert!(names.contains(&"proj-skill"), "{names:?}");
    let not_dir = send(
        &td,
        client_request(
            "GET",
            &format!(
                "/api/v1/skills?cwd={}",
                project.path().join("missing").display()
            ),
            token,
            "web",
        ),
    )
    .await;
    assert_error(&not_dir, 400, "invalid_request");

    // Read-only sessions can list; activation needs an interactive grant.
    let (exchange_response, cookie) = exchange(&td, token, Some("read")).await;
    assert_ok(&exchange_response, 200);
    assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/skills").cookie(&cookie),
        )
        .await,
        200,
    );
    let denied = send(
        &td,
        HttpRequest::new("POST", "/api/v1/skills/demo/activate")
            .cookie(&cookie)
            .header("content-type", "application/json")
            .raw_body(b"{\"args\":\"\"}".to_vec()),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");
}

#[tokio::test]
async fn tools_catalog_lists_the_builtin_registry() {
    let td = start_daemon().await;
    let token = td.token();
    let listed = assert_ok(
        &send(&td, client_request("GET", "/api/v1/tools", token, "web")).await,
        200,
    );
    let tools = listed["tools"].as_array().expect("tools");
    assert!(
        tools.len() >= 20,
        "expected the builtin registry, got {}",
        tools.len()
    );
    let read = tools
        .iter()
        .find(|tool| tool["name"] == "Read")
        .expect("Read tool");
    assert_eq!(read["read_only"], true);
    assert_eq!(read["source"], "builtin");
    assert!(read["parameters"].is_object(), "{read}");
    assert!(read["description"].as_str().is_some_and(|d| !d.is_empty()));
    let bash = tools
        .iter()
        .find(|tool| tool["name"] == "Bash")
        .expect("Bash tool");
    assert_eq!(bash["read_only"], false);
    assert_eq!(bash["destructive"], true);

    // The catalog is readable with the read grant.
    let (exchange_response, cookie) = exchange(&td, token, Some("read")).await;
    assert_ok(&exchange_response, 200);
    assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/tools").cookie(&cookie),
        )
        .await,
        200,
    );
}
