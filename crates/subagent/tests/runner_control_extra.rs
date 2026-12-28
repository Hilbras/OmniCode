//! Live control (steer/stop) and stop-tree tests (spec 0019c).

mod common;

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use omnicode_agent::{ApprovalOutcome, ApprovalPrompt};
use omnicode_providers::{ModelRequest, StopReason, StreamEvent};
use omnicode_subagent::{ChildModel, ChildModelContext, SubagentRunner};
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

fn wait_until<F: FnMut() -> bool>(mut check: F) -> bool {
    for _ in 0..400 {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

struct GateModel {
    calls: Mutex<Vec<ModelRequest>>,
    first_started: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
    file: String,
}

impl ChildModel for GateModel {
    fn call(
        &self,
        _ctx: &ChildModelContext,
        request: ModelRequest,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>> {
        let step = {
            let mut calls = self.calls.lock().unwrap();
            calls.push(request);
            calls.len()
        };
        if step == 1 {
            self.first_started.store(true, Ordering::SeqCst);
            let release = self.release.clone();
            let file = self.file.clone();
            return Box::pin(async move {
                while !release.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                Ok(vec![
                    StreamEvent::TextDelta {
                        text: "reading".into(),
                    },
                    StreamEvent::ToolCall {
                        id: "r1".into(),
                        name: "Read".into(),
                        args: json!({"path": file}),
                    },
                    StreamEvent::Done {
                        stop: StopReason::ToolUse,
                    },
                ])
            });
        }
        Box::pin(async move { text("steered done") })
    }

    fn approve(
        &self,
        _ctx: &ChildModelContext,
        _prompt: ApprovalPrompt,
    ) -> Pin<Box<dyn Future<Output = ApprovalOutcome> + Send + '_>> {
        Box::pin(async { ApprovalOutcome::Allow })
    }
}

#[test]
fn steer_reaches_child_at_next_step_and_tracks_progress() {
    let h = harness();
    let note = h.cwd.join("note.txt");
    std::fs::write(&note, "hello note").unwrap();
    let model = Arc::new(GateModel {
        calls: Mutex::new(Vec::new()),
        first_started: Arc::new(AtomicBool::new(false)),
        release: Arc::new(AtomicBool::new(false)),
        file: note.display().to_string(),
    });
    let runner = SubagentRunner::new(settings(&h, model.clone()));
    let outcome =
        block_on(runner.spawn(request("read the note", "steer target task", true))).unwrap();
    assert_eq!(outcome.status, "background");
    assert!(
        wait_until(|| model.first_started.load(Ordering::SeqCst)),
        "child first model call did not start"
    );
    let info = block_on(SubagentPort::steer(&runner, "agent-1", "change course now")).unwrap();
    assert!(info.progress.contains("steer queued"), "{}", info.progress);
    assert!(wait_until(|| {
        block_on(SubagentPort::list(&runner))
            .unwrap()
            .iter()
            .any(|i| i.agent_id == "agent-1" && i.status == "running")
    }));
    model.release.store(true, Ordering::SeqCst);
    assert!(
        wait_until(|| {
            block_on(SubagentPort::list(&runner))
                .unwrap()
                .iter()
                .any(|i| i.agent_id == "agent-1" && i.status == "completed")
        }),
        "child did not complete"
    );
    let calls = model.calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    let second = serde_json::to_string(&calls[1].messages).unwrap();
    assert!(second.contains("change course now"), "{second}");
    let infos = block_on(SubagentPort::list(&runner)).unwrap();
    let info = infos.iter().find(|i| i.agent_id == "agent-1").unwrap();
    assert!(info.tool_count >= 1);
    assert!(info.heartbeat_ms > 0);
    assert!(
        info.transcript_path
            .as_deref()
            .is_some_and(|p| std::path::Path::new(p).exists())
    );
    let err = block_on(SubagentPort::steer(&runner, "agent-1", "too late")).unwrap_err();
    assert!(err.contains("not running"), "{err}");
}

#[test]
fn stop_returns_partial_result() {
    let h = harness();
    let model = ScriptedModel::new(vec![Ok(vec![
        StreamEvent::TextDelta {
            text: "partial progress".into(),
        },
        StreamEvent::ToolCall {
            id: "b1".into(),
            name: "Bash".into(),
            args: json!({"command": "sleep 5"}),
        },
        StreamEvent::Done {
            stop: StopReason::ToolUse,
        },
    ])]);
    let mut s = settings(&h, model);
    s.permission_mode = "yolo".into();
    let runner = SubagentRunner::new(s);
    block_on(runner.spawn(request("long command", "stop partial task", true))).unwrap();
    assert!(
        wait_until(|| {
            block_on(SubagentPort::list(&runner))
                .unwrap()
                .iter()
                .any(|i| i.agent_id == "agent-1" && i.tool_count >= 1)
        }),
        "child did not start its tool"
    );
    let stopped = block_on(SubagentPort::stop(&runner, "agent-1")).unwrap();
    assert!(stopped.stopped);
    assert_eq!(stopped.info.status, "stopped");
    assert!(
        stopped.result.contains("partial progress"),
        "{}",
        stopped.result
    );
    let records = h
        .store
        .lock()
        .unwrap()
        .records(&h.session_id, "main")
        .unwrap();
    let completed = records
        .iter()
        .filter(|r| r.kind == "agent_completed")
        .collect::<Vec<_>>();
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].payload["stopped"], true);
}

struct TreeModel {
    parent_calls: AtomicUsize,
    observed: Mutex<Vec<Arc<AtomicBool>>>,
}

fn pending_watch(
    ctx: &ChildModelContext,
    observed: Arc<AtomicBool>,
) -> Pin<Box<dyn Future<Output = Result<Vec<StreamEvent>, String>> + Send + 'static>> {
    let cancel = ctx.cancel.clone();
    std::thread::spawn(move || {
        for _ in 0..600 {
            if cancel.is_cancelled() {
                observed.store(true, Ordering::SeqCst);
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    Box::pin(async { std::future::pending::<Result<Vec<StreamEvent>, String>>().await })
}

impl ChildModel for TreeModel {
    fn call(
        &self,
        ctx: &ChildModelContext,
        request: ModelRequest,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>> {
        let encoded = serde_json::to_string(&request.messages).unwrap();
        if encoded.contains("grandchild task prompt") {
            let flag = Arc::new(AtomicBool::new(false));
            self.observed.lock().unwrap().push(flag.clone());
            return pending_watch(ctx, flag);
        }
        if encoded.contains("parent task prompt") {
            let step = self.parent_calls.fetch_add(1, Ordering::SeqCst) + 1;
            if step == 1 {
                return Box::pin(async {
                    Ok(vec![
                        StreamEvent::TextDelta {
                            text: "parent started".into(),
                        },
                        StreamEvent::ToolCall {
                            id: "d1".into(),
                            name: "Agent".into(),
                            args: json!({
                                "prompt": "grandchild task prompt",
                                "description": "grandchild work task",
                                "run_in_background": true
                            }),
                        },
                        StreamEvent::Done {
                            stop: StopReason::ToolUse,
                        },
                    ])
                });
            }
            let flag = Arc::new(AtomicBool::new(false));
            self.observed.lock().unwrap().push(flag.clone());
            return pending_watch(ctx, flag);
        }
        Box::pin(async { text("unexpected") })
    }
}

#[test]
fn stop_tree_stops_descendants() {
    let h = harness();
    let model = Arc::new(TreeModel {
        parent_calls: AtomicUsize::new(0),
        observed: Mutex::new(Vec::new()),
    });
    let mut s = settings(&h, model.clone()).with_limits(10, 2);
    s.permission_mode = "yolo".into();
    let runner = SubagentRunner::new(s);
    block_on(runner.spawn(request("parent task prompt", "parent root task", true))).unwrap();
    assert!(
        wait_until(|| {
            let infos = block_on(SubagentPort::list(&runner)).unwrap();
            infos.len() == 2 && infos.iter().all(|i| i.status == "running")
        }),
        "child and grandchild did not both start"
    );
    let stopped = block_on(SubagentPort::stop(&runner, "agent-1")).unwrap();
    assert!(stopped.stopped);
    let infos = block_on(SubagentPort::list(&runner)).unwrap();
    for info in &infos {
        assert_eq!(info.status, "stopped", "{info:?}");
    }
    assert!(
        wait_until(|| model
            .observed
            .lock()
            .unwrap()
            .iter()
            .all(|flag| flag.load(Ordering::SeqCst))),
        "descendant cancellation was not observed"
    );
    let records = h
        .store
        .lock()
        .unwrap()
        .records(&h.session_id, "main")
        .unwrap();
    assert!(
        records
            .iter()
            .filter(|r| r.kind == "agent_completed" && r.payload["stopped"] == true)
            .count()
            >= 1
    );
}
