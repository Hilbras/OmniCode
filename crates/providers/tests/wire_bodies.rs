//! Wire request body tests (OpenAI Chat, Anthropic, Google GenAI) + presets.

use omnicode_providers::{
    AuthStyle, Message, ModelRequest, StopReason, StreamEvent, Wire, infer_wire, preset,
};

#[test]
fn presets_and_wire_inference() {
    let p = preset("anthropic").unwrap();
    assert_eq!(p.wire, Wire::Anthropic);
    assert_eq!(p.auth, AuthStyle::ApiKey);
    assert_eq!(infer_wire("anthropic", "", "x"), Wire::Anthropic);
    assert_eq!(
        infer_wire("custom", "https://api.anthropic.com/v1", ""),
        Wire::Anthropic
    );
    assert_eq!(
        infer_wire("custom", "https://generativelanguage.googleapis.com", ""),
        Wire::GoogleGenAi
    );
    assert_eq!(
        infer_wire("custom", "https://api.example.com/v1", ""),
        Wire::OpenAiChat
    );
    assert_eq!(infer_wire("xai-grok", "", ""), Wire::OpenAiChat);
}

#[test]
fn chat_body_includes_history_tool_results_and_tools() {
    let request = ModelRequest {
        model: "gpt-5".into(),
        messages: vec![
            Message::user("read a.txt"),
            omnicode_providers::Message {
                role: omnicode_providers::Role::Assistant,
                blocks: vec![
                    omnicode_providers::Block::Text {
                        text: "sure".into(),
                    },
                    omnicode_providers::Block::ToolCall {
                        id: "call_1".into(),
                        name: "Read".into(),
                        args: serde_json::json!({"path": "a.txt"}),
                    },
                ],
                origin: Default::default(),
            },
            omnicode_providers::Message {
                role: omnicode_providers::Role::Tool,
                blocks: vec![omnicode_providers::Block::ToolResult {
                    call_id: "call_1".into(),
                    name: "Read".into(),
                    content: "contents".into(),
                    is_error: false,
                }],
                origin: Default::default(),
            },
        ],
        tools: vec![omnicode_providers::ToolSpec {
            name: "Read".into(),
            description: "read".into(),
            parameters: serde_json::json!({"type": "object"}),
        }],
        system: Some("sys".into()),
        max_tokens: Some(50),
        effort: Some("high".into()),
        tool_choice: None,
    };
    let body = omnicode_providers::openai::chat_body(&request);
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][1]["role"], "user");
    assert_eq!(body["messages"][2]["tool_calls"][0]["id"], "call_1");
    let tool_then_user: Vec<&str> = body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .skip(3)
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(tool_then_user, vec!["tool"]);
    assert_eq!(body["messages"][3]["tool_call_id"], "call_1");
    assert_eq!(body["max_tokens"], 50);
    assert_eq!(body["reasoning_effort"], "high");
    assert_eq!(body["tools"][0]["function"]["name"], "Read");
}

#[test]
fn anthropic_body_uses_tool_result_blocks_and_input_schema() {
    let request = ModelRequest {
        model: "claude-sonnet-4-5".into(),
        messages: vec![
            Message::user("read a.txt"),
            omnicode_providers::Message {
                role: omnicode_providers::Role::Assistant,
                blocks: vec![omnicode_providers::Block::ToolCall {
                    id: "toolu_1".into(),
                    name: "Read".into(),
                    args: serde_json::json!({"path": "a.txt"}),
                }],
                origin: Default::default(),
            },
            omnicode_providers::Message {
                role: omnicode_providers::Role::Tool,
                blocks: vec![omnicode_providers::Block::ToolResult {
                    call_id: "toolu_1".into(),
                    name: "Read".into(),
                    content: "contents".into(),
                    is_error: false,
                }],
                origin: Default::default(),
            },
        ],
        tools: vec![omnicode_providers::ToolSpec {
            name: "Read".into(),
            description: "read".into(),
            parameters: serde_json::json!({"type": "object"}),
        }],
        system: Some("sys".into()),
        max_tokens: None,
        effort: None,
        tool_choice: None,
    };
    let body = omnicode_providers::anthropic::messages_body(&request);
    assert_eq!(body["system"], "sys");
    assert_eq!(body["messages"][1]["content"][0]["type"], "tool_use");
    assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
    assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "toolu_1");
    assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
    assert_eq!(body["max_tokens"], 8192);
}

#[test]
fn google_body_maps_system_tools_and_function_response() {
    let request = ModelRequest {
        model: "gemini-2.5-pro".into(),
        messages: vec![
            Message::user("read a.txt"),
            omnicode_providers::Message {
                role: omnicode_providers::Role::Tool,
                blocks: vec![omnicode_providers::Block::ToolResult {
                    call_id: "c1".into(),
                    name: "Read".into(),
                    content: r#"{"text":"hi"}"#.into(),
                    is_error: false,
                }],
                origin: Default::default(),
            },
        ],
        tools: vec![omnicode_providers::ToolSpec {
            name: "Read".into(),
            description: "read".into(),
            parameters: serde_json::json!({"type": "object"}),
        }],
        system: Some("sys".into()),
        max_tokens: Some(64),
        effort: None,
        tool_choice: None,
    };
    let body = omnicode_providers::google::generate_body(&request);
    assert_eq!(body["systemInstruction"]["parts"][0]["text"], "sys");
    assert_eq!(
        body["contents"][1]["parts"][0]["functionResponse"]["name"],
        "Read"
    );
    assert_eq!(body["tools"][0]["functionDeclarations"][0]["name"], "Read");
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 64);
    // Ensure the response helper accepts streamed deltas.
    let response = omnicode_providers::adapter::assemble(&[
        StreamEvent::TextDelta { text: "x".into() },
        StreamEvent::Done {
            stop: StopReason::EndTurn,
        },
    ]);
    assert_eq!(response.text, "x");
}

#[test]
fn internal_on_off_effort_tokens_are_not_sent_on_the_wire() {
    let base = |effort: Option<&str>| ModelRequest {
        model: "deepseek/deepseek-v4.1-flash".into(),
        messages: vec![Message::user("hi")],
        tools: vec![],
        system: None,
        max_tokens: None,
        effort: effort.map(str::to_string),
        tool_choice: None,
    };
    // `off` / `on` are picker toggles, not wire values (tokenrouter rejects them).
    for token in ["off", "on", ""] {
        let chat = omnicode_providers::openai::chat_body(&base(Some(token)));
        assert!(
            chat.get("reasoning_effort").is_none(),
            "chat sent reasoning_effort for {token:?}: {chat}"
        );
        let responses = omnicode_providers::openai_responses::responses_body(&base(Some(token)));
        assert!(
            responses.get("reasoning").is_none(),
            "responses sent reasoning for {token:?}: {responses}"
        );
    }
    // Concrete efforts pass through on both wires.
    let chat = omnicode_providers::openai::chat_body(&base(Some("high")));
    assert_eq!(chat["reasoning_effort"], "high");
    let responses = omnicode_providers::openai_responses::responses_body(&base(Some("low")));
    assert_eq!(responses["reasoning"]["effort"], "low");
    assert_eq!(responses["reasoning"]["summary"], "auto");
    // `none` is a concrete wire value the provider accepts.
    let chat = omnicode_providers::openai::chat_body(&base(Some("none")));
    assert_eq!(chat["reasoning_effort"], "none");
}
