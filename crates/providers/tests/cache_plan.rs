//! Prompt-cache plan, canonical tool ordering, and final-step tool-choice tests.

use omnicode_providers::cache_plan::{
    self, CachePlanOptions, CacheTtl, SystemPlan, is_litellm_route, is_one_shot, plan_for,
    supports_cache_control,
};
use omnicode_providers::{Block, Message, ModelRequest, Role, ToolSpec, Wire};

fn spec(name: &str) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: format!("{name} tool"),
        parameters: serde_json::json!({"type": "object", "properties": {"x": {"type": "string"}}}),
    }
}

fn tools() -> Vec<ToolSpec> {
    vec![spec("Read")]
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

fn assistant(text: &str) -> Message {
    Message {
        role: Role::Assistant,
        blocks: vec![Block::Text { text: text.into() }],
        origin: Default::default(),
    }
}

fn tool_result(call_id: &str) -> Message {
    Message {
        role: Role::Tool,
        blocks: vec![Block::ToolResult {
            call_id: call_id.into(),
            name: "Read".into(),
            content: "ok".into(),
            is_error: false,
        }],
        origin: Default::default(),
    }
}

fn alternating(count: usize) -> Vec<Message> {
    let mut out = Vec::new();
    for i in 0..count {
        if i % 2 == 0 {
            out.push(Message::user(format!("u{i}")));
        } else {
            out.push(assistant(&format!("a{i}")));
        }
    }
    out
}

fn options() -> CachePlanOptions {
    CachePlanOptions {
        enabled: true,
        ttl: CacheTtl::FiveMinutes,
    }
}

fn marker(value: &serde_json::Value) -> Option<&serde_json::Value> {
    value.get("cache_control")
}

#[test]
fn anthropic_static_prefix_marks_system_halves_and_last_two_messages() {
    let system = "identity\n\n# Environment\nos: linux";
    let req = request(Some(system), alternating(5), tools());
    let plan = plan_for(
        &req,
        Wire::Anthropic,
        "https://api.anthropic.com",
        options(),
    );
    assert!(plan.enabled && plan.is_active());
    assert_eq!(plan.ttl, CacheTtl::FiveMinutes);
    assert!(plan.mark_tool_results);
    assert_eq!(
        plan.system,
        Some(SystemPlan {
            static_prefix: true,
            end: true,
        })
    );
    assert_eq!(plan.message_breakpoints, vec![3, 4]);

    let body = omnicode_providers::anthropic::messages_body_with_plan(&req, &plan);
    let blocks = body["system"].as_array().unwrap();
    assert_eq!(blocks.len(), 2);
    let joined = format!(
        "{}{}",
        blocks[0]["text"].as_str().unwrap(),
        blocks[1]["text"].as_str().unwrap()
    );
    assert_eq!(joined, system);
    assert_eq!(marker(&blocks[0]).unwrap()["type"], "ephemeral");
    assert_eq!(marker(&blocks[0]).unwrap()["ttl"], "5m");
    assert_eq!(marker(&blocks[1]).unwrap()["ttl"], "5m");
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 5);
    for index in [3usize, 4] {
        assert!(
            marker(&messages[index]["content"][0]).is_some(),
            "message {index} should carry a breakpoint"
        );
    }
    for index in [0usize, 1, 2] {
        assert!(
            marker(&messages[index]["content"][0]).is_none(),
            "message {index} must stay unmarked"
        );
    }
}

#[test]
fn anthropic_without_static_prefix_marks_one_system_and_last_three() {
    let req = request(Some("plain system"), alternating(5), tools());
    let plan = plan_for(
        &req,
        Wire::Anthropic,
        "https://api.anthropic.com",
        options(),
    );
    assert_eq!(
        plan.system,
        Some(SystemPlan {
            static_prefix: false,
            end: true,
        })
    );
    assert_eq!(plan.message_breakpoints, vec![2, 3, 4]);
    let body = omnicode_providers::anthropic::messages_body_with_plan(&req, &plan);
    let blocks = body["system"].as_array().unwrap();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0]["text"], "plain system");
    assert!(marker(&blocks[0]).is_some());
    let messages = body["messages"].as_array().unwrap();
    for index in [2usize, 3, 4] {
        assert!(marker(&messages[index]["content"][0]).is_some());
    }
    for index in [0usize, 1] {
        assert!(marker(&messages[index]["content"][0]).is_none());
    }
}

#[test]
fn anthropic_no_system_marks_last_four_messages() {
    let req = request(None, alternating(5), tools());
    let plan = plan_for(
        &req,
        Wire::Anthropic,
        "https://api.anthropic.com",
        options(),
    );
    assert_eq!(plan.system, None);
    assert_eq!(plan.message_breakpoints, vec![1, 2, 3, 4]);
    let body = omnicode_providers::anthropic::messages_body_with_plan(&req, &plan);
    assert!(body.get("system").is_none());
    let messages = body["messages"].as_array().unwrap();
    assert!(marker(&messages[0]["content"][0]).is_none());
    for index in [1usize, 2, 3, 4] {
        assert!(marker(&messages[index]["content"][0]).is_some());
    }
}

#[test]
fn one_shot_requests_skip_markers() {
    let req = request(Some("sys"), vec![Message::user("hi")], Vec::new());
    assert!(is_one_shot(&req));
    let plan = plan_for(
        &req,
        Wire::Anthropic,
        "https://api.anthropic.com",
        options(),
    );
    assert!(!plan.enabled && !plan.is_active());
    assert!(plan.system.is_none());
    assert!(plan.message_breakpoints.is_empty());
    let body = omnicode_providers::anthropic::messages_body_with_plan(&req, &plan);
    assert_eq!(body["system"], "sys");
    assert!(!body.to_string().contains("cache_control"));

    // Empty requests are one-shot too.
    assert!(is_one_shot(&request(None, Vec::new(), Vec::new())));

    // Tools keep a single-user request cacheable.
    let with_tools = request(Some("sys"), vec![Message::user("hi")], tools());
    assert!(!is_one_shot(&with_tools));
    let plan = plan_for(
        &with_tools,
        Wire::Anthropic,
        "https://api.anthropic.com",
        options(),
    );
    assert!(plan.enabled);
    assert_eq!(plan.message_breakpoints, vec![0]);
    let body = omnicode_providers::anthropic::messages_body_with_plan(&with_tools, &plan);
    let messages = body["messages"].as_array().unwrap();
    assert!(marker(&messages[0]["content"][0]).is_some());

    // An assistant/tool history is never one-shot.
    let history = request(None, vec![Message::user("q"), assistant("a")], Vec::new());
    assert!(!is_one_shot(&history));
    let plan = plan_for(
        &history,
        Wire::Anthropic,
        "https://api.anthropic.com",
        options(),
    );
    assert_eq!(plan.message_breakpoints, vec![0, 1]);
}

#[test]
fn one_hour_ttl_is_shared_by_every_breakpoint() {
    let req = request(
        Some("identity\n\n# Environment\nos: linux"),
        alternating(4),
        tools(),
    );
    let long = CachePlanOptions {
        enabled: true,
        ttl: CacheTtl::OneHour,
    };
    let plan = plan_for(&req, Wire::Anthropic, "https://api.anthropic.com", long);
    assert_eq!(plan.ttl, CacheTtl::OneHour);
    let body = omnicode_providers::anthropic::messages_body_with_plan(&req, &plan);
    let blocks = body["system"].as_array().unwrap();
    for block in blocks {
        assert_eq!(marker(block).unwrap()["ttl"], "1h");
    }
    let messages = body["messages"].as_array().unwrap();
    for index in [2usize, 3] {
        assert_eq!(marker(&messages[index]["content"][0]).unwrap()["ttl"], "1h");
    }
}

#[test]
fn litellm_route_omits_tool_result_markers() {
    assert!(is_litellm_route("http://127.0.0.1:4000/v1"));
    assert!(is_litellm_route("https://LiteLLM.internal/v1"));
    assert!(!is_litellm_route("https://api.anthropic.com"));
    assert!(!is_litellm_route("https://api.openai.com/v1"));

    let messages = vec![
        Message::user("question"),
        Message {
            role: Role::Assistant,
            blocks: vec![Block::ToolCall {
                id: "t1".into(),
                name: "Read".into(),
                args: serde_json::json!({}),
            }],
            origin: Default::default(),
        },
        tool_result("t1"),
        Message::user("follow-up"),
        assistant("answer"),
        Message::user("next"),
    ];
    let req = request(None, messages, tools());

    let lite = plan_for(&req, Wire::Anthropic, "http://127.0.0.1:4000/v1", options());
    assert!(!lite.mark_tool_results);
    assert!(!lite.message_breakpoints.contains(&2));
    assert_eq!(lite.message_breakpoints, vec![1, 3, 4, 5]);
    let body = omnicode_providers::anthropic::messages_body_with_plan(&req, &lite);
    let rendered = body["messages"].as_array().unwrap();
    assert_eq!(rendered.len(), 6);
    assert!(marker(&rendered[2]["content"][0]).is_none());
    assert!(marker(&rendered[1]["content"][0]).is_some());
    assert!(marker(&rendered[3]["content"][0]).is_some());

    let direct = plan_for(
        &req,
        Wire::Anthropic,
        "https://api.anthropic.com",
        options(),
    );
    assert!(direct.mark_tool_results);
    assert_eq!(direct.message_breakpoints, vec![2, 3, 4, 5]);
    let body = omnicode_providers::anthropic::messages_body_with_plan(&req, &direct);
    let rendered = body["messages"].as_array().unwrap();
    assert!(marker(&rendered[2]["content"][0]).is_some());
}

#[test]
fn other_wires_are_unchanged_and_unsupported() {
    assert!(supports_cache_control(Wire::Anthropic));
    for wire in [Wire::OpenAiChat, Wire::OpenAiResponses, Wire::GoogleGenAi] {
        assert!(!supports_cache_control(wire));
        let req = request(Some("sys"), alternating(4), tools());
        let plan = plan_for(&req, wire, "https://api.example.com", options());
        assert!(!plan.enabled && !plan.is_active());
        let bodies = [
            omnicode_providers::openai::chat_body(&req),
            omnicode_providers::openai_responses::responses_body(&req),
            omnicode_providers::google::generate_body(&req),
        ];
        for body in bodies {
            assert!(!body.to_string().contains("cache_control"));
        }
    }
    // The undecorated Anthropic helper stays marker-free.
    let req = request(Some("sys"), alternating(4), tools());
    let plain = omnicode_providers::anthropic::messages_body(&req);
    assert!(!plain.to_string().contains("cache_control"));
    assert_eq!(plain["system"], "sys");
}

#[test]
fn cache_plan_module_is_exported() {
    let req = request(Some("sys"), vec![Message::user("hi")], tools());
    let plan = cache_plan::plan_for(
        &req,
        Wire::Anthropic,
        "https://api.anthropic.com",
        options(),
    );
    assert!(plan.enabled);
    assert!(plan.system.is_some());
}
