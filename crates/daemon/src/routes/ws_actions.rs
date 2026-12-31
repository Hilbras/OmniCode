//! WebSocket approval/question decision frame handlers (typed contract).

use axum::extract::ws::WebSocket;
use omnicode_sdk::approvals::{ApprovalDecision, ApprovalResponse, QuestionAnswer};

use crate::auth::{AuthContext, Grant};
use crate::contract::{ErrorFrame, FrameError, ServerFrame};
use crate::error::ApiError;
use crate::state::DaemonState;

/// Send a frame straight on the socket; `false` when the connection is gone.
pub(crate) async fn send_frame(socket: &mut WebSocket, frame: &ServerFrame) -> bool {
    socket
        .send(axum::extract::ws::Message::Text(frame.to_text().into()))
        .await
        .is_ok()
}

pub(crate) async fn send_error(socket: &mut WebSocket, error: &FrameError) -> bool {
    send_frame(socket, &error.to_error_frame()).await
}

pub(crate) fn api_error_frame(error: &ApiError) -> ServerFrame {
    ServerFrame::Error(ErrorFrame {
        code: error.code.as_str().to_string(),
        message: error.message.clone(),
        path: None,
    })
}

fn forbidden(what: &str) -> FrameError {
    FrameError::new("forbidden_grant", what)
}

pub(crate) async fn handle_approval_decision(
    state: &DaemonState,
    auth: &AuthContext,
    socket: &mut WebSocket,
    id: String,
    decision: ApprovalDecision,
    reason: Option<String>,
) -> bool {
    if !auth.grant.at_least(Grant::Interactive) {
        return send_error(
            socket,
            &forbidden("approval decisions require the 'interactive' grant"),
        )
        .await;
    }
    let response = ApprovalResponse { decision, reason };
    match state
        .sessions
        .broker()
        .respond_approval(&id, response, &auth.identity)
    {
        Ok(_) => true,
        Err(error) => {
            let mapped = error.into_api("approval");
            send_frame(socket, &api_error_frame(&mapped)).await
        }
    }
}

pub(crate) async fn handle_question_answer(
    state: &DaemonState,
    auth: &AuthContext,
    socket: &mut WebSocket,
    id: String,
    answer: QuestionAnswer,
) -> bool {
    if !auth.grant.at_least(Grant::Interactive) {
        return send_error(
            socket,
            &forbidden("question answers require the 'interactive' grant"),
        )
        .await;
    }
    match state
        .sessions
        .broker()
        .respond_question(&id, answer, &auth.identity)
    {
        Ok(_) => true,
        Err(error) => {
            let mapped = error.into_api("question");
            send_frame(socket, &api_error_frame(&mapped)).await
        }
    }
}
