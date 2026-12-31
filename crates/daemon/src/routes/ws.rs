//! WebSocket endpoint (`/ws`): single-use ticket/token handshake, typed
//! control frames, replay + live event frames through the encode-once feed
//! and approval/question responses.

use std::collections::HashMap;
use std::sync::Arc;

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use omnicode_sdk::log_sync_marker;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::admission::RequestId;
use crate::auth::{AuthContext, AuthExtract, Grant};
use crate::contract::{
    ClientFrame, ErrorFrame, FrameError, PongFrame, ServerFrame, SubscribedFrame,
    UnsubscribedFrame, parse_client_frame,
};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::feed::{
    EncodedFrame, EventFeed, SubscriberOverflowError, SubscriberQueue, Subscription,
};
use crate::routes::ws_actions::{
    api_error_frame, handle_approval_decision, handle_question_answer, send_error, send_frame,
};
use crate::routes::{parse_query, require};
use crate::service::map_sdk_error;
use crate::state::DaemonState;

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

/// One live connection: a bounded event queue fed by the shared feed, an
/// unbounded control path for broker broadcasts, and inline control replies.
pub(crate) struct Connection {
    socket: WebSocket,
    feed: EventFeed,
    queue: SubscriberQueue,
    events: mpsc::Receiver<Arc<EncodedFrame>>,
    control: mpsc::UnboundedReceiver<Arc<str>>,
    failures: mpsc::UnboundedReceiver<SubscriberOverflowError>,
    subscriptions: HashMap<String, Subscription>,
    /// Terminal binary frames queued for this connection (id, encoded frame).
    pub(crate) terminal_tx: mpsc::UnboundedSender<(String, Vec<u8>)>,
    pub(crate) terminal_events: mpsc::UnboundedReceiver<(String, Vec<u8>)>,
    /// Terminals attached over this connection with the granted role.
    pub(crate) attached_terminals: HashMap<String, omnicode_pty::Role>,
}

impl Connection {
    pub(crate) async fn send_text(&mut self, text: &str) -> bool {
        // The message owns its bytes; the JSON encode itself happened once.
        self.socket
            .send(Message::Text(text.to_owned().into()))
            .await
            .is_ok()
    }

    /// Send one binary frame (terminal data).
    pub(crate) async fn send_binary(&mut self, bytes: Vec<u8>) -> bool {
        self.socket
            .send(Message::Binary(bytes.into()))
            .await
            .is_ok()
    }

    /// Send an error frame.
    pub(crate) async fn send_error(&mut self, frame: &ServerFrame) -> bool {
        self.send_text(&frame.to_text()).await
    }

    /// Accepted frames drain before the overflow failure surfaces.
    async fn fail(&mut self, error: SubscriberOverflowError) {
        while let Ok(frame) = self.events.try_recv() {
            if !self.send_text(&frame.json).await {
                return;
            }
        }
        let frame = ServerFrame::Error(ErrorFrame {
            code: "subscriber_overflow".into(),
            message: error.to_string(),
            path: None,
        });
        let _ = self.send_text(&frame.to_text()).await;
    }
}

async fn connection_loop(state: Arc<DaemonState>, socket: WebSocket, auth: AuthContext) {
    let feed = state.sessions.feed().clone();
    let (control_tx, control) = mpsc::unbounded_channel::<Arc<str>>();
    let conn_id = state
        .sessions
        .broker()
        .register(auth.grant, auth.identity.clone(), control_tx);
    let (queue, events, failures) = feed.new_queue(conn_id);
    let (terminal_tx, terminal_events) = mpsc::unbounded_channel::<(String, Vec<u8>)>();
    let mut connection = Connection {
        socket,
        feed: feed.clone(),
        queue,
        events,
        control,
        failures,
        subscriptions: HashMap::new(),
        terminal_tx,
        terminal_events,
        attached_terminals: HashMap::new(),
    };
    loop {
        tokio::select! {
            incoming = connection.socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if !handle_text_frame(&state, &auth, &mut connection, text.as_str()).await {
                            break;
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if connection.socket.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(Message::Binary(bytes))) => {
                        if !crate::routes::ws_terminal::handle_binary(
                            &state,
                            &mut connection,
                            bytes.as_ref(),
                        )
                        .await
                        {
                            break;
                        }
                    }
                    Some(Err(_)) => break,
                }
            }
            outgoing = connection.events.recv() => {
                match outgoing {
                    Some(frame) => {
                        if !connection.send_text(&frame.json).await {
                            break;
                        }
                    }
                    None => break,
                }
            }
            Some(text) = connection.control.recv() => {
                if !connection.send_text(&text).await {
                    break;
                }
            }
            Some(error) = connection.failures.recv() => {
                connection.fail(error).await;
                break;
            }
            Some((terminal_id, bytes)) = connection.terminal_events.recv() => {
                if connection.attached_terminals.contains_key(&terminal_id)
                    && !connection.send_binary(bytes).await
                {
                    break;
                }
            }
        }
    }
    for terminal_id in connection.attached_terminals.keys() {
        let _ = state
            .terminals
            .detach(terminal_id, &auth.identity.client_id);
    }
    drop(connection.subscriptions);
    feed.remove_connection(conn_id);
    state.sessions.broker().unregister(conn_id);
}

async fn handle_text_frame(
    state: &Arc<DaemonState>,
    auth: &AuthContext,
    connection: &mut Connection,
    text: &str,
) -> bool {
    let frame: Value = match serde_json::from_str(text) {
        Ok(frame) => frame,
        Err(_) => {
            return send_error(
                &mut connection.socket,
                &FrameError::new("invalid_json", "frame is not valid JSON"),
            )
            .await;
        }
    };
    let parsed = match parse_client_frame(&frame) {
        Ok(parsed) => parsed,
        Err(error) => return send_error(&mut connection.socket, &error).await,
    };
    match parsed {
        ClientFrame::Ping { id } => {
            send_frame(&mut connection.socket, &ServerFrame::Pong(PongFrame { id })).await
        }
        ClientFrame::Unsubscribe { session_id } => {
            connection.subscriptions.remove(&session_id);
            send_frame(
                &mut connection.socket,
                &ServerFrame::Unsubscribed(UnsubscribedFrame { session_id }),
            )
            .await
        }
        ClientFrame::Subscribe {
            session_id,
            after,
            kinds,
        } => subscribe_frame(state, connection, &session_id, after, kinds).await,
        ClientFrame::ApprovalDecision {
            id,
            decision,
            reason,
        } => {
            handle_approval_decision(state, auth, &mut connection.socket, id, decision, reason)
                .await
        }
        ClientFrame::QuestionAnswer { id, answer } => {
            handle_question_answer(state, auth, &mut connection.socket, id, answer).await
        }
        ClientFrame::TerminalAttach {
            terminal_id,
            ticket,
            offset,
        } => {
            crate::routes::ws_terminal::handle_attach(
                state,
                auth,
                connection,
                terminal_id,
                ticket,
                offset,
            )
            .await
        }
        ClientFrame::TerminalDetach { terminal_id } => {
            crate::routes::ws_terminal::handle_detach(state, auth, connection, terminal_id).await
        }
    }
}

/// Register with the feed first (catch-up buffering), replay durable history
/// directly, emit the sync marker, then hand the subscription over to live
/// delivery. Replay and marker never consume queue capacity.
async fn subscribe_frame(
    state: &Arc<DaemonState>,
    connection: &mut Connection,
    session_id: &str,
    after: u64,
    kinds: Vec<String>,
) -> bool {
    let runtime = match state.sessions.runtime(session_id) {
        Ok(runtime) => runtime,
        Err(error) => return send_frame(&mut connection.socket, &api_error_frame(&error)).await,
    };
    // Drop the previous subscription first: its removal targets the same
    // (connection, session) entry the new one is about to occupy.
    connection.subscriptions.remove(session_id);
    let subscription = connection
        .feed
        .subscribe(&connection.queue, session_id, kinds.clone());
    let log = match runtime.handle.log_after(after, false) {
        Ok(log) => log,
        Err(error) => {
            drop(subscription);
            let mapped = map_sdk_error(error);
            return send_frame(&mut connection.socket, &api_error_frame(&mapped)).await;
        }
    };
    let watermark = log.watermark;
    let replay_count = log.replay.len();
    let subscribed = ServerFrame::Subscribed(SubscribedFrame {
        session_id: session_id.to_string(),
        after,
        watermark,
        replay_count,
        following: true,
    });
    if !send_frame(&mut connection.socket, &subscribed).await {
        return false;
    }
    for event in &log.replay {
        let frame = EncodedFrame::encode(session_id, event);
        if !frame.matches(&kinds) {
            continue;
        }
        if !connection.send_text(&frame.json).await {
            return false;
        }
    }
    let marker = log_sync_marker(session_id, after, watermark, replay_count);
    let marker = EncodedFrame::encode(session_id, &marker);
    if !connection.send_text(&marker.json).await {
        return false;
    }
    if connection.feed.release(&subscription, watermark).is_err() {
        // Evicted: the connection's failure branch reports it after draining.
        return true;
    }
    connection
        .subscriptions
        .insert(session_id.to_string(), subscription);
    true
}
