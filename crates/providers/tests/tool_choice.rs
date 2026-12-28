//! Final-step tool-choice encoding and canonical tool-schema stability tests.

use omnicode_providers::{
    Block, Message, ModelRequest, Role, ToolChoice, ToolSpec, canonical_tool_specs,
};

fn spec(name: &str) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: format!("{name} tool"),
        parameters: serde_json::json!({"type": "object", "properties": {"x": {"type": "string"}}}),
    }
}

fn request(system: Option<&str>, messages: Vec<Message>, tools: Vec<ToolSpec>) -> ModelRequest {
    ModelRequest {
        model: "claude-sonnet-4-5".into(),
        messages,
        tools,
        system: system.map(str::to_string),
        max_tokens: None,
        effort: None,
        tool_choice: None,
    }
}

fn alternating(count: usize) -> Vec<Message> {
    let mut out = Vec::new();
    for i in 0..count {
        if i % 2 == 0 {
            out.push(Message::user(format!("u{i}")));
        } else {
            out.push(Message {
                role: Role::Assistant,
                blocks: vec![Block::Text {
                    text: format!("a{i}"),
                }],
                origin: Default::default(),
            });
        }
    }
    out
}

#[test]
fn tool_choice_none_is_encoded_on_every_wire() {
    let mut req = request(
        Some("sys"),
        vec![Message::user("hi")],
        vec![spec("Zeta"), spec("Alpha"), spec("Mid")],
    );
    req.tool_choice = Some(ToolChoice::None);

    let chat = omnicode_providers::openai::chat_body(&req);
    assert_eq!(chat["tool_choice"], "none");
    let chat_names: Vec<&str> = chat["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap())
        .collect();
    assert_eq!(chat_names, vec!["Alpha", "Mid", "Zeta"]);

    let responses = omnicode_providers::openai_responses::responses_body(&req);
    assert_eq!(responses["tool_choice"], "none");
    let response_names: Vec<&str> = responses["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(response_names, vec!["Alpha", "Mid", "Zeta"]);

    let anthropic = omnicode_providers::anthropic::messages_body(&req);
    assert_eq!(anthropic["tool_choice"]["type"], "none");
    let anthropic_names: Vec<&str> = anthropic["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(anthropic_names, vec!["Alpha", "Mid", "Zeta"]);

    let google = omnicode_providers::google::generate_body(&req);
    assert_eq!(
        google["toolConfig"]["functionCallingConfig"]["mode"],
        "NONE"
    );
    let google_names: Vec<&str> = google["tools"][0]["functionDeclarations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(google_names, vec!["Alpha", "Mid", "Zeta"]);

    // Default/auto leaves the existing wire shape alone.
    let mut auto = req.clone();
    auto.tool_choice = Some(ToolChoice::Auto);
    assert_eq!(
        omnicode_providers::openai::chat_body(&auto)["tool_choice"],
        "auto"
    );
    assert!(
        omnicode_providers::openai_responses::responses_body(&auto)
            .get("tool_choice")
            .is_none()
    );
    assert!(
        omnicode_providers::anthropic::messages_body(&auto)
            .get("tool_choice")
            .is_none()
    );
    assert!(
        omnicode_providers::google::generate_body(&auto)
            .get("toolConfig")
            .is_none()
    );
}

#[test]
fn tool_schema_json_is_byte_identical_across_builds() {
    let forward = vec![spec("Zeta"), spec("Alpha"), spec("Mid")];
    let mut backward = forward.clone();
    backward.reverse();
    let req_a = request(Some("sys"), alternating(3), forward);
    let req_b = request(Some("sys"), alternating(3), backward);

    assert_eq!(
        canonical_tool_specs(&req_a.tools),
        canonical_tool_specs(&req_b.tools)
    );
    let canonical = canonical_tool_specs(&req_a.tools);
    let names: Vec<&str> = canonical.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["Alpha", "Mid", "Zeta"]);

    let bodies_a = [
        omnicode_providers::openai::chat_body(&req_a),
        omnicode_providers::openai_responses::responses_body(&req_a),
        omnicode_providers::anthropic::messages_body(&req_a),
        omnicode_providers::google::generate_body(&req_a),
    ];
    let bodies_b = [
        omnicode_providers::openai::chat_body(&req_b),
        omnicode_providers::openai_responses::responses_body(&req_b),
        omnicode_providers::anthropic::messages_body(&req_b),
        omnicode_providers::google::generate_body(&req_b),
    ];
    for (a, b) in bodies_a.iter().zip(bodies_b.iter()) {
        let json_a = serde_json::to_string(a).unwrap();
        let json_b = serde_json::to_string(b).unwrap();
        assert_eq!(json_a, json_b);
    }
}
