//! End-to-end live swarm turn through the real SDK/agent loop and TUI
//! projection: parent streams AgentSwarm args, two children run, panel
//! receives live agent_spawned/completed + child events and stays one panel.

mod common;

use std::time::Duration;

use common::{app_with, screen, serve, sse, type_line, wait_until};
use omnicode_tui::TranscriptKind;
use omnicode_tui::keys::key_enter;
use omnicode_tui::swarm_panel::SwarmPhase;

#[test]
fn live_swarm_turn_populates_one_panel_with_child_lifecycle_and_results() {
    let env_name = "OMNICODE_TUI_SWARM_LIVE_KEY";
    unsafe { std::env::set_var(env_name, "sk-test") };
    let args = serde_json::json!({
        "description": "Review changed files",
        "prompt_template": "Review {{item}}",
        "items": ["src/a.ts", "src/b.ts"]
    })
    .to_string();
    let parent_call = sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_sw","function":{"name":"AgentSwarm","arguments":args}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":8,"completion_tokens":4}}),
    ]);
    let child_one = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"child result one"},"finish_reason":"stop"}],"usage":{"prompt_tokens":4,"completion_tokens":3}}),
    ]);
    let child_two = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"child result two"},"finish_reason":"stop"}],"usage":{"prompt_tokens":4,"completion_tokens":3}}),
    ]);
    let parent_final = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"Swarm finished."},"finish_reason":"stop"}],"usage":{"prompt_tokens":12,"completion_tokens":3}}),
    ]);
    let base = serve(vec![parent_call, child_one, child_two, parent_final]);
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_with(dir.path(), &base, "yolo", env_name);
    type_line(&mut app, "run the swarm");
    app.handle_key(&key_enter());
    let done = wait_until(&mut app, Duration::from_secs(10), |a| !a.is_turn_active());
    assert!(done, "turn did not finish: {:?}", app.transcript);

    let panels: Vec<_> = app
        .transcript
        .iter()
        .filter_map(|item| match &item.kind {
            TranscriptKind::SwarmPanel(panel) => Some(panel),
            _ => None,
        })
        .collect();
    assert_eq!(
        panels.len(),
        1,
        "expected one swarm panel: {:?}",
        app.transcript
    );
    let panel = panels[0];
    assert_eq!(panel.members.len(), 2);
    assert!(panel.input_complete);
    assert!(!panel.tool_active);
    assert_eq!(panel.model.as_deref(), Some("test-model"), "{panel:?}");
    assert_eq!(panel.effort.as_deref(), Some("medium"), "{panel:?}");
    for member in &panel.members {
        assert_eq!(member.phase, SwarmPhase::Completed, "{member:?}");
        assert!(member.agent_id.is_some(), "{member:?}");
        assert!(member.ticks >= 1, "{member:?}");
    }
    assert!(
        !app.transcript
            .iter()
            .any(|item| matches!(&item.kind, TranscriptKind::Subagent(_))),
        "swarm children must not become separate subagent cards: {:?}",
        app.transcript
    );
    let rendered = screen(&app);
    assert!(
        rendered.contains("Agent Swarm ─ Review changed files"),
        "{rendered}"
    );
    assert!(rendered.contains("test-model · medium"), "{rendered}");
    assert!(rendered.contains("✓ child result"), "{rendered}");
    assert!(rendered.contains("Completed."), "{rendered}");
    assert!(!rendered.contains("Subagents ("), "{rendered}");
}

fn serve_delayed(responses: Vec<(String, u64)>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = std::sync::Arc::new(std::sync::Mutex::new(responses));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let queue = queue.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut end = None;
                while let Ok(n) = stream.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if end.is_none() {
                        end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
                    }
                    if let Some(e) = end {
                        let head = String::from_utf8_lossy(&buf[..e]).to_ascii_lowercase();
                        let cl = head
                            .lines()
                            .find_map(|l| {
                                l.strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        let total = e + cl;
                        if buf.len() >= total {
                            break;
                        }
                    }
                }
                let (body, delay) = {
                    let mut q = queue.lock().unwrap();
                    if q.is_empty() {
                        (String::new(), 0)
                    } else {
                        q.remove(0)
                    }
                };
                if delay > 0 {
                    std::thread::sleep(Duration::from_millis(delay));
                }
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            });
        }
    });
    format!("http://{addr}")
}

#[test]
fn live_swarm_panel_shows_running_state_model_and_no_generic_agent_card() {
    let env_name = "OMNICODE_TUI_SWARM_LIVE_KEY_2";
    unsafe { std::env::set_var(env_name, "sk-test") };
    let args = serde_json::json!({
        "description": "Review changed files",
        "prompt_template": "Review {{item}}",
        "items": ["src/a.ts", "src/b.ts"]
    })
    .to_string();
    let parent_call = sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_sw2","function":{"name":"AgentSwarm","arguments":args}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":8,"completion_tokens":4}}),
    ]);
    let child = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"slow child result"},"finish_reason":"stop"}],"usage":{"prompt_tokens":4,"completion_tokens":3}}),
    ]);
    let final_step = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":12,"completion_tokens":2}}),
    ]);
    let base = serve_delayed(vec![
        (parent_call, 0),
        (child.clone(), 500),
        (child, 500),
        (final_step, 0),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_with(dir.path(), &base, "yolo", env_name);
    type_line(&mut app, "run the swarm");
    app.handle_key(&key_enter());

    let running = wait_until(&mut app, Duration::from_secs(5), |a| {
        a.transcript.iter().any(|item| match &item.kind {
            TranscriptKind::SwarmPanel(panel) => {
                panel.model.is_some()
                    && panel.members.iter().any(|m| m.phase == SwarmPhase::Running)
            }
            _ => false,
        })
    });
    assert!(running, "panel never entered running: {:?}", app.transcript);
    let mid = screen(&app);
    assert!(mid.contains("test-model · medium"), "{mid}");
    assert!(mid.contains("Working…"), "{mid}");
    assert!(
        omnicode_tui::motion::MOON_FRAMES
            .iter()
            .any(|f| mid.contains(&format!("  {f} Working…"))),
        "moon spinner should move into the swarm status line: {mid}"
    );
    assert!(
        !app.transcript
            .iter()
            .any(|item| matches!(&item.kind, TranscriptKind::Tool(card) if card.name == "Agent")),
        "no generic Agent tool card: {:?}",
        app.transcript
    );

    let done = wait_until(&mut app, Duration::from_secs(10), |a| !a.is_turn_active());
    assert!(done, "turn did not finish: {:?}", app.transcript);
    let final_screen = screen(&app);
    assert!(
        final_screen.contains("✓ slow child result"),
        "{final_screen}"
    );
    assert!(final_screen.contains("Completed."), "{final_screen}");
}
