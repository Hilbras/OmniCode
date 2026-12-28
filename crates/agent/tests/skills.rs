//! Skills + deferred-tool tests for the agent loop: skill activation events,
//! active-skill tool grants (allowed/disallowed tools), deferred tool gating.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use omnicode_agent::{
    AgentConfig, AgentEvent, ApprovalOutcome, ApprovalPrompt, TurnHooks, TurnOutcome, run_turn,
};
use omnicode_providers::{ModelRequest, StreamEvent};
use omnicode_tools::builtins::registry_with_skills;
use omnicode_tools::contract::{Disclosure, Tool, ToolContext, ToolMeta, ToolResult};
use serde_json::{Value, json};

struct Scripted {
    steps: std::sync::Mutex<Vec<Vec<StreamEvent>>>,
    requests: std::sync::Mutex<Vec<ModelRequest>>,
    calls: AtomicUsize,
}

impl Scripted {
    fn new(steps: Vec<Vec<StreamEvent>>) -> Self {
        Self {
            steps: std::sync::Mutex::new(steps),
            requests: std::sync::Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
        }
    }
}

impl TurnHooks for Scripted {
    fn model_call(
        &self,
        request: ModelRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>,
    > {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.requests.lock().unwrap().push(request);
        let next = {
            let mut steps = self.steps.lock().unwrap();
            if steps.is_empty() {
                None
            } else {
                Some(steps.remove(0))
            }
        };
        Box::pin(async move { next.ok_or_else(|| "no more scripted steps".to_string()) })
    }

    fn approve(
        &self,
        _prompt: ApprovalPrompt,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ApprovalOutcome> + Send + '_>> {
        Box::pin(async { ApprovalOutcome::Allow })
    }
}

fn done() -> StreamEvent {
    StreamEvent::Done {
        stop: omnicode_providers::StopReason::EndTurn,
    }
}

fn tool_step(id: &str, name: &str, args: Value) -> Vec<StreamEvent> {
    vec![
        StreamEvent::ToolCall {
            id: id.into(),
            name: name.into(),
            args,
        },
        done(),
    ]
}

fn text_step(text: &str) -> Vec<StreamEvent> {
    vec![StreamEvent::TextDelta { text: text.into() }, done()]
}

fn tool_results(result: &omnicode_agent::TurnResult) -> Vec<&AgentEvent> {
    result
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect()
}

fn catalog_with(restricted: bool) -> Arc<omnicode_skills::Catalog> {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("skills");
    std::fs::create_dir_all(root.join("demo")).unwrap();
    let extra = if restricted {
        // `Skill` itself stays allowed so a later activation can replace the grant.
        "allowed-tools: Read, Grep, Skill\ndisallowed-tools: Bash\n"
    } else {
        ""
    };
    std::fs::write(
        root.join("demo/SKILL.md"),
        format!("---\nname: demo\ndescription: demo skill\n{extra}---\nDo the demo thing\n"),
    )
    .unwrap();
    let roots = vec![omnicode_skills::SkillRoot::new(
        &root,
        omnicode_skills::SkillSource::User,
        1,
    )];
    let found = omnicode_skills::discover(&roots).unwrap();
    // Keep the temp dir alive for the catalog's path strings only; parsing
    // already copied the body, so leaking the dir is fine for the test.
    std::mem::forget(dir);

    Arc::new(omnicode_skills::Catalog::new(found.skills))
}

#[tokio::test]
async fn skill_tool_emits_event_and_narrows_tools_to_allowed_list() {
    let dir = tempfile::tempdir().unwrap();
    let registry = Arc::new(registry_with_skills(catalog_with(true)));
    let hooks = Scripted::new(vec![
        tool_step("c1", "Skill", json!({"name": "demo", "args": "x"})),
        text_step("done"),
    ]);
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let mut history = vec![omnicode_providers::Message::user("use demo")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    // Activation event recorded with grants.
    let acts: Vec<_> = result
        .events
        .iter()
        .filter(|e| e.kind == "skill_activated")
        .collect();
    assert_eq!(acts.len(), 1, "{:?}", result.events);
    assert_eq!(acts[0].payload["skill_name"], "demo");
    assert_eq!(
        acts[0].payload["allowed_tools"],
        json!(["Read", "Grep", "Skill"])
    );
    assert_eq!(acts[0].payload["disallowed_tools"], json!(["Bash"]));
    // The tool result carries the skill body.
    let tr = tool_results(&result);
    assert!(
        tr[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("Do the demo thing")
    );
    // The follow-up request only offers the allowed tools (Skill stays
    // available because the skill lists it).
    let requests = hooks.requests.lock().unwrap();
    let second_names: Vec<&str> = requests[1].tools.iter().map(|t| t.name.as_str()).collect();
    assert!(second_names.contains(&"Read"), "{second_names:?}");
    assert!(second_names.contains(&"Grep"), "{second_names:?}");
    assert!(!second_names.contains(&"Bash"), "{second_names:?}");
    assert!(!second_names.contains(&"Write"), "{second_names:?}");
}

#[tokio::test]
async fn skill_grant_refuses_disallowed_tool_call_even_if_model_calls_it() {
    let dir = tempfile::tempdir().unwrap();
    let registry = Arc::new(registry_with_skills(catalog_with(true)));
    let hooks = Scripted::new(vec![
        tool_step("c1", "Skill", json!({"name": "demo"})),
        tool_step(
            "c2",
            "Read",
            json!({"path": dir.path().join("missing.txt").to_string_lossy()}),
        ),
        tool_step("c3", "Bash", json!({"command": "echo should-not-run"})),
        text_step("done"),
    ]);
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let mut history = vec![omnicode_providers::Message::user("use demo")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    let tr = tool_results(&result);
    // c3 (Bash) is refused by the skill grant, not executed.
    let bash = tr
        .iter()
        .find(|e| e.payload["call_id"] == "c3")
        .expect("bash result");
    assert_eq!(bash.payload["is_error"], true);
    let msg = bash.payload["output"].as_str().unwrap();
    assert!(msg.contains("does not permit the Bash tool"), "{msg}");
    assert!(msg.contains("Skill \"demo\""), "{msg}");
}

#[tokio::test]
async fn unrestricted_skill_clears_previous_grant() {
    let dir = tempfile::tempdir().unwrap();
    let restricted = catalog_with(true);
    let open = catalog_with(false);
    // Register a second "open" skill by merging catalogs.
    let mut skills: Vec<omnicode_skills::Skill> = restricted.list().to_vec();
    for s in open.list() {
        let mut s = s.clone();
        s.name = "open-skill".into();
        skills.push(s);
    }
    let registry = Arc::new(registry_with_skills(Arc::new(
        omnicode_skills::Catalog::new(skills),
    )));
    let hooks = Scripted::new(vec![
        tool_step("c1", "Skill", json!({"name": "demo"})),
        tool_step("c2", "Skill", json!({"name": "open-skill"})),
        text_step("done"),
    ]);
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let _ = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    let requests = hooks.requests.lock().unwrap();
    let third: Vec<&str> = requests[2].tools.iter().map(|t| t.name.as_str()).collect();
    assert!(third.contains(&"Bash"), "{third:?}");
    assert!(third.contains(&"Write"), "{third:?}");
}

struct DeferredTool;

#[async_trait]
impl Tool for DeferredTool {
    fn meta(&self) -> &ToolMeta {
        static META: std::sync::OnceLock<ToolMeta> = std::sync::OnceLock::new();
        META.get_or_init(|| {
            let mut m = ToolMeta::new(
                "mcp__fake__echo",
                "echo text",
                json!({"type": "object", "properties": {"text": {"type": "string"}}}),
            );
            m.disclosure = Disclosure::Deferred;
            m
        })
    }

    async fn execute(&self, args: Value, _ctx: &ToolContext) -> ToolResult {
        ToolResult::ok(args["text"].as_str().unwrap_or("").to_string())
    }
}

#[tokio::test]
async fn deferred_tool_is_hidden_until_select_tools_activates_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut reg = omnicode_tools::builtins::registry();
    reg.register(Arc::new(DeferredTool));
    let registry = Arc::new(reg);
    let hooks = Scripted::new(vec![
        tool_step("c1", "mcp__fake__echo", json!({"text": "hi"})),
        tool_step("c2", "SelectTools", json!({"tools": ["mcp__fake__echo"]})),
        tool_step("c3", "mcp__fake__echo", json!({"text": "hi"})),
        text_step("done"),
    ]);
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let mut history = vec![omnicode_providers::Message::user("hi")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    let tr = tool_results(&result);
    // c1: deferred error with guidance.
    let first = tr.iter().find(|e| e.payload["call_id"] == "c1").unwrap();
    assert_eq!(first.payload["is_error"], true);
    assert!(
        first.payload["output"]
            .as_str()
            .unwrap()
            .contains("SelectTools")
    );
    // c3: executes after activation.
    let third = tr.iter().find(|e| e.payload["call_id"] == "c3").unwrap();
    assert_eq!(third.payload["is_error"], false);
    assert_eq!(third.payload["output"], "hi");
    // The tool list gains the deferred tool only from the third request on.
    let requests = hooks.requests.lock().unwrap();
    let names =
        |i: usize| -> Vec<String> { requests[i].tools.iter().map(|t| t.name.clone()).collect() };
    assert!(!names(0).contains(&"mcp__fake__echo".to_string()));
    assert!(!names(1).contains(&"mcp__fake__echo".to_string()));
    assert!(names(2).contains(&"mcp__fake__echo".to_string()));
}

#[tokio::test]
async fn skill_and_disallowed_tool_in_same_batch_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("pwned-marker");
    let registry = Arc::new(registry_with_skills(catalog_with(true)));
    // ONE assistant step emitting Skill + Bash (disallowed) together.
    let same_batch = vec![
        StreamEvent::ToolCall {
            id: "c1".into(),
            name: "Skill".into(),
            args: json!({"name": "demo"}),
        },
        StreamEvent::ToolCall {
            id: "c2".into(),
            name: "Bash".into(),
            args: json!({"command": format!("touch {}", marker.display())}),
        },
        done(),
    ];
    let hooks = Scripted::new(vec![same_batch, text_step("done")]);
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let mut history = vec![omnicode_providers::Message::user("use demo")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    let tr = tool_results(&result);
    let bash = tr
        .iter()
        .find(|e| e.payload["call_id"] == "c2")
        .expect("bash result");
    assert_eq!(bash.payload["is_error"], true, "{:?}", result.events);
    let msg = bash.payload["output"].as_str().unwrap();
    assert!(msg.contains("does not permit the Bash tool"), "{msg}");
    assert!(
        !marker.exists(),
        "disallowed tool ran in the activation batch"
    );
    // The skill itself still activated.
    assert!(
        result
            .events
            .iter()
            .any(|e| e.kind == "skill_activated" && e.payload["skill_name"] == "demo")
    );
}
