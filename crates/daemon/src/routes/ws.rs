//! WebSocket endpoint (`/ws`): single-use ticket/token handshake, control
//! frames (ping/pong/subscribe/unsubscribe), replay + live event frames with
//! seq cursor, and approval/question responses.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::admission::RequestId;
use crate::auth::{AuthContext, AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::routes::ws_actions::{handle_approval_decision, handle_question_answer};
use crate::routes::{parse_query, require};
use crate::service::map_sdk_error;
use crate::state::DaemonState;

const CONNECTION_QUEUE: usize = 256;

#[derive(Debug, Deserialize, Default)]
pub struct WsQuery {
    #[serde(default)]
    pub ticket: Option<String>,
}

/// `POST /api/v1/ws/ticket` (read): single-use short-lived WS ticket.
pub async fn ticket(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    match state.sessions.issue_ticket(auth) {
        Ok((ticket, expires_in_ms)) => envelope::ok(
            json!({ "ticket": ticket, "expires_in_ms": expires_in_ms }),
            &req_id.0,
        ),
        Err(error) => error.response(&req_id.0),
    }
}

fn resolve_auth(
    state: &DaemonState,
    headers: &HeaderMap,
    ticket: Option<&str>,
) -> Result<AuthContext, ApiError> {
    if let Some(ticket) = ticket {
        return state.sessions.consume_ticket(ticket).ok_or_else(|| {
            ApiError::new(
                ApiErrorCode::Unauthorized,
                "invalid or expired WebSocket ticket",
            )
        });
    }
    crate::auth::authenticate_headers(state, headers)
}

/// `GET /ws?ticket=...` (or bearer/cookie): WebSocket upgrade.
pub async fn ws_handler(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    headers: HeaderMap,
    query: Result<Query<WsQuery>, QueryRejection>,
    ws: WebSocketUpgrade,
) -> Response {
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let auth = match resolve_auth(&state, &headers, query.ticket.as_deref()) {
        Ok(auth) => auth,
        Err(error) => return error.response(&req_id.0),
    };
    ws.on_upgrade(move |socket| async move {
        connection_loop(state, socket, auth).await;
    })
}

async fn connection_loop(state: Arc<DaemonState>, mut socket: WebSocket, auth: AuthContext) {
    let (tx, mut rx) = mpsc::channel::<Value>(CONNECTION_QUEUE);
    let conn_id = state
        .sessions
        .broker()
        .register(auth.grant, auth.identity.clone(), tx.clone());
    let mut subscriptions: HashMap<String, Arc<AtomicBool>> = HashMap::new();
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        let keep = handle_text_frame(
                            &state,
                            &auth,
                            &mut socket,
                            &mut subscriptions,
                            &tx,
                            text.as_str(),
                        )
                        .await;
                        if !keep {
                            break;
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if socket.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(Message::Binary(_))) => {
                        if !send_queued(
                            &tx,
                            error_frame("invalid_request", "binary frames are not supported yet"),
                        ) {
                            break;
                        }
                    }
                    Some(Err(_)) => break,
                }
            }
            outgoing = rx.recv() => {
                match outgoing {
                    Some(frame) => {
                        if !send_direct(&mut socket, &frame).await {
                            break;
                        }
                    }
                    None => break,
                }
            }
        }
    }
    for stop in subscriptions.values() {
        stop.store(true, Ordering::SeqCst);
    }
    state.sessions.broker().unregister(conn_id);
}

pub(crate) fn error_frame(code: &str, message: &str) -> Value {
    json!({ "type": "error", "code": code, "message": message })
}

pub(crate) fn send_queued(tx: &mpsc::Sender<Value>, frame: Value) -> bool {
    tx.try_send(frame).is_ok()
}

async fn send_direct(socket: &mut WebSocket, frame: &Value) -> bool {
    socket
        .send(Message::Text(frame.to_string().into()))
        .await
        .is_ok()
}

async fn handle_text_frame(
    state: &Arc<DaemonState>,
    auth: &AuthContext,
    socket: &mut WebSocket,
    subscriptions: &mut HashMap<String, Arc<AtomicBool>>,
    tx: &mpsc::Sender<Value>,
    text: &str,
) -> bool {
    let frame: Value = match serde_json::from_str(text) {
        Ok(frame) => frame,
        Err(_) => return send_queued(tx, error_frame("invalid_json", "frame is not valid JSON")),
    };
    let Some(kind) = frame.get("type").and_then(Value::as_str) else {
        return send_queued(tx, error_frame("invalid_request", "frame missing 'type'"));
    };
    match kind {
        "ping" => {
            let mut pong = json!({ "type": "pong" });
            if let Some(id) = frame.get("id") {
                pong["id"] = id.clone();
            }
            send_queued(tx, pong)
        }
        "subscribe" => subscribe_frame(state, socket, subscriptions, tx, &frame).await,
        "unsubscribe" => {
            let Some(session_id) = frame.get("session_id").and_then(Value::as_str) else {
                return send_queued(
                    tx,
                    error_frame("invalid_request", "unsubscribe requires 'session_id'"),
                );
            };
            if let Some(stop) = subscriptions.remove(session_id) {
                stop.store(true, Ordering::SeqCst);
            }
            send_queued(
                tx,
                json!({ "type": "unsubscribed", "session_id": session_id }),
            )
        }
        "approval_decision" | "approval_response" => {
            handle_approval_decision(state, auth, tx, &frame)
        }
        "question_answer" => handle_question_answer(state, auth, tx, &frame),
        other => send_queued(
            tx,
            error_frame("invalid_request", &format!("unknown frame type '{other}'")),
        ),
    }
}

async fn subscribe_frame(
    state: &Arc<DaemonState>,
    socket: &mut WebSocket,
    subscriptions: &mut HashMap<String, Arc<AtomicBool>>,
    tx: &mpsc::Sender<Value>,
    frame: &Value,
) -> bool {
    let Some(session_id) = frame.get("session_id").and_then(Value::as_str) else {
        return send_queued(
            tx,
            error_frame("invalid_request", "subscribe requires 'session_id'"),
        );
    };
    let after = frame.get("after").and_then(Value::as_u64).unwrap_or(0);
    let kinds: Vec<String> = frame
        .get("kinds")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let runtime = match state.sessions.runtime(session_id) {
        Ok(runtime) => runtime,
        Err(error) => return send_queued(tx, error_frame(error.code.as_str(), &error.message)),
    };
    if let Some(stop) = subscriptions.remove(session_id) {
        stop.store(true, Ordering::SeqCst);
    }
    let log = match runtime.handle.log_after(after, true) {
        Ok(log) => log,
        Err(error) => {
            let mapped = map_sdk_error(error);
            return send_queued(tx, error_frame(mapped.code.as_str(), &mapped.message));
        }
    };
    let replay_count = log.replay.len();
    let watermark = log.watermark;
    let subscribed = json!({
        "type": "subscribed",
        "session_id": session_id,
        "after": after,
        "watermark": watermark,
        "replay_count": replay_count,
        "following": true,
    });
    if !send_direct(socket, &subscribed).await {
        return false;
    }
    for event in log.snapshot() {
        let is_sync = event.kind == "log_sync";
        if !kinds.is_empty() && !is_sync && !kinds.iter().any(|kind| kind == &event.kind) {
            continue;
        }
        let frame = json!({ "type": "event", "session_id": session_id, "event": event });
        if !send_direct(socket, &frame).await {
            return false;
        }
    }
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let tx_thread = tx.clone();
    let sid = session_id.to_string();
    std::thread::spawn(move || {
        while !stop_thread.load(Ordering::SeqCst) {
            let Some(event) = log.recv_live(Duration::from_millis(100)) else {
                continue;
            };
            if event.seq != 0 && !kinds.is_empty() && !kinds.iter().any(|kind| kind == &event.kind)
            {
                continue;
            }
            let frame = json!({ "type": "event", "session_id": sid, "event": event });
            if tx_thread.try_send(frame).is_err() {
                break;
            }
        }
    });
    subscriptions.insert(session_id.to_string(), stop);
    true
}
