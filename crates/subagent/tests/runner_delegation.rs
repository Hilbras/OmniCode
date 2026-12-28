//! Delegation depth/roles, blocked tools, concurrency cap, live control
//! (steer/stop/continue), stop-tree and heartbeats (spec 0019c).

mod common;

use common::*;
use omnicode_providers::ModelRequest;
use omnicode_subagent::SubagentRunner;
use omnicode_tools::{SubagentPort, SubagentRequest};
use serde_json::json;

fn request(prompt: &str, description: &str, background: bool) -> SubagentRequest {
    SubagentRequest {
        prompt: prompt.into(),
        description: description.into(),
        run_in_background: background,
        ..SubagentRequest::default()
    }
}

fn tool_names(request: &ModelRequest) -> Vec<String> {
    request.tools.iter().map(|t| t.name.clone()).collect()
}

#[test]
fn concurrency_cap_blocks_and_depth_rejects() {
    let h = harness();
    let first_model = ScriptedModel::pending();
    let mut s = settings(&h, first_model).with_limits(1, 1);
    s.permission_mode = "yolo".into();
    let runner = SubagentRunner::new(s.clone());
    let first = block_on(runner.spawn(request("hold slot", "hold slot task", true))).unwrap();
    assert_eq!(first.status, "background");
    assert_eq!(first.role, "leaf");
    let second = block_on(runner.spawn(request("second task", "second task here", false)));
    let err = second.unwrap_err();
    assert!(err.contains("max_concurrent_children"), "{err}");
    assert!(err.contains("limit reached (1)"), "{err}");
    let stopped = block_on(SubagentPort::stop(&runner, "agent-1")).unwrap();
    assert!(stopped.stopped);
    assert_eq!(stopped.info.status, "stopped");

    let second_model = ScriptedModel::new(vec![text("second finished")]);
    let mut s2 = s.clone();
    s2.model = second_model;
    let runner2 = SubagentRunner::new(s2);
    let third = block_on(runner2.spawn(request("third task", "third task here", false))).unwrap();
    assert_eq!(third.result, "second finished");

    // Parent already at max depth cannot spawn.
    let depth_model = ScriptedModel::new(vec![text("never")]);
    let mut deep = settings(&h, depth_model);
    deep.depth = 1;
    deep.max_spawn_depth = 1;
    let deep_runner = SubagentRunner::new(deep);
    let err = block_on(deep_runner.spawn(request("too deep", "too deep task", false))).unwrap_err();
    assert!(err.contains("delegation depth limit reached"), "{err}");
    assert!(err.contains("max_spawn_depth=1"), "{err}");
}

#[test]
fn nested_orchestrator_depth_roles_and_tool_inheritance() {
    let h = harness();
    let model = ScriptedModel::new(vec![
        tool_call(
            "d1",
            "Agent",
            json!({
                "prompt": "grandchild work prompt",
                "description": "grandchild task work",
                "run_in_background": false
            }),
        ),
        text("grandchild result"),
        text("child final"),
    ]);
    let mut s = settings(&h, model.clone()).with_limits(10, 2);
    s.permission_mode = "yolo".into();
    let runner = SubagentRunner::new(s);
    let outcome =
        block_on(runner.spawn(request("parent task prompt", "parent task work", false))).unwrap();
    assert_eq!(outcome.result, "child final");
    assert_eq!(outcome.role, "orchestrator");
    assert_eq!(outcome.depth, 1);

    let calls = model.calls();
    assert_eq!(
        calls.len(),
        3,
        "child call 1, grandchild call, child call 2"
    );
    let child_tools = tool_names(&calls[0]);
    assert!(
        child_tools.contains(&"Agent".to_string()),
        "{child_tools:?}"
    );
    assert!(!child_tools.contains(&"AskUserQuestion".to_string()));
    let grandchild_tools = tool_names(&calls[1]);
    assert!(
        !grandchild_tools.contains(&"Agent".to_string()),
        "{grandchild_tools:?}"
    );
    assert!(!grandchild_tools.contains(&"AskUserQuestion".to_string()));
    assert!(grandchild_tools.contains(&"Read".to_string()));

    let infos = block_on(SubagentPort::list(&runner)).unwrap();
    assert_eq!(infos.len(), 2);
    let child = infos.iter().find(|i| i.agent_id == "agent-1").unwrap();
    assert_eq!(child.role, "orchestrator");
    assert_eq!(child.depth, 1);
    assert_eq!(child.status, "completed");
    assert_eq!(child.children, vec!["agent-2".to_string()]);
    let grandchild = infos.iter().find(|i| i.agent_id == "agent-2").unwrap();
    assert_eq!(grandchild.role, "leaf");
    assert_eq!(grandchild.depth, 2);
    assert_eq!(grandchild.parent_agent, "agent-1");
    assert!(
        grandchild
            .transcript_path
            .as_deref()
            .is_some_and(|p| std::path::Path::new(p).exists())
    );

    // Kill switch forces every child to leaf even when depth remains.
    let leaf_model = ScriptedModel::new(vec![text("leaf done")]);
    let mut s = settings(&h, leaf_model.clone()).with_limits(10, 2);
    s.orchestrator_enabled = false;
    s.permission_mode = "yolo".into();
    let leaf_runner = SubagentRunner::new(s);
    let leaf = block_on(leaf_runner.spawn(request("leaf task", "leaf task work", false))).unwrap();
    assert_eq!(leaf.role, "leaf");
    assert!(!tool_names(&leaf_model.calls()[0]).contains(&"Agent".to_string()));
}

#[test]
fn blocked_tools_are_hidden_and_refused() {
    let h = harness();
    let model = ScriptedModel::new(vec![
        tool_call("q1", "AskUserQuestion", json!({"questions": []})),
        text("done after refusal"),
    ]);
    let runner = SubagentRunner::new(settings(&h, model.clone()));
    let outcome =
        block_on(runner.spawn(request("ask something", "blocked tool check", false))).unwrap();
    assert_eq!(outcome.status, "completed");
    let calls = model.calls();
    assert_eq!(calls.len(), 2);
    let tools = tool_names(&calls[0]);
    assert!(!tools.contains(&"AskUserQuestion".to_string()), "{tools:?}");
    assert!(!tools.contains(&"Agent".to_string()), "{tools:?}");
    let second = serde_json::to_string(&calls[1].messages).unwrap();
    assert!(
        second.contains("tool 'AskUserQuestion' is not allowed for this agent"),
        "{second}"
    );
}
