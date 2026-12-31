//! Terminal frames on `/ws` (spec 0054b R13): JSON `terminal_attach` /
//! `terminal_detach` control frames and binary data frames.
//!
//! Binary layout: `[kind: u8][id_len: u8][terminal id][payload]`.
//! Server → client: `0x01` output (`seq: u64 BE`, bytes), `0x02` EOF,
//! `0x03` exit (`code: i32 BE`, `i32::MIN` = none), `0x04` resized
//! (`rows: u16 BE`, `cols: u16 BE`). Client → server: `0x10` input (bytes),
//! `0x11` resize (`rows: u16 BE`, `cols: u16 BE`).

use omnicode_pty::{PtyEvent, Role};
use serde_json::Value;

use crate::auth::AuthContext;
use crate::contract::{
    ErrorFrame, FrameError, ServerFrame, TerminalAttachedFrame, TerminalDetachedFrame,
};
use crate::routes::ws::Connection;
use crate::routes::ws_actions::api_error_frame;
use crate::state::DaemonState;

pub const KIND_OUTPUT: u8 = 0x01;
pub const KIND_EOF: u8 = 0x02;
pub const KIND_EXIT: u8 = 0x03;
pub const KIND_RESIZED: u8 = 0x04;
pub const KIND_INPUT: u8 = 0x10;
pub const KIND_RESIZE: u8 = 0x11;

fn encode(kind: u8, id: &str, tail: &[u8]) -> Vec<u8> {
    let id = id.as_bytes();
    let len = id.len().min(255);
    let mut out = Vec::with_capacity(2 + len + tail.len());
    out.push(kind);
    out.push(len as u8);
    out.extend_from_slice(&id[..len]);
    out.extend_from_slice(tail);
    out
}

pub fn encode_output(id: &str, seq: u64, data: &[u8]) -> Vec<u8> {
    let mut tail = Vec::with_capacity(8 + data.len());
    tail.extend_from_slice(&seq.to_be_bytes());
    tail.extend_from_slice(data);
    encode(KIND_OUTPUT, id, &tail)
}

pub fn encode_eof(id: &str) -> Vec<u8> {
    encode(KIND_EOF, id, &[])
}

pub fn encode_exit(id: &str, code: Option<i32>) -> Vec<u8> {
    let code = code.unwrap_or(i32::MIN);
    encode(KIND_EXIT, id, &code.to_be_bytes())
}

pub fn encode_resized(id: &str, rows: u16, cols: u16) -> Vec<u8> {
    let mut tail = Vec::with_capacity(4);
    tail.extend_from_slice(&rows.to_be_bytes());
    tail.extend_from_slice(&cols.to_be_bytes());
    encode(KIND_RESIZED, id, &tail)
}

/// Binary frame for one PTY event (titles are read from snapshots).
pub fn event_frame(terminal_id: &str, event: &PtyEvent) -> Vec<u8> {
    match event {
        PtyEvent::Output { seq, data } => encode_output(terminal_id, *seq, data),
        PtyEvent::Eof => encode_eof(terminal_id),
        PtyEvent::Exited { code } => encode_exit(terminal_id, *code),
        PtyEvent::Resized { rows, cols } => encode_resized(terminal_id, *rows, *cols),
        PtyEvent::Title { .. } => Vec::new(),
    }
}

/// A parsed client binary frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientBinary {
    Input {
        terminal_id: String,
        data: Vec<u8>,
    },
    Resize {
        terminal_id: String,
        rows: u16,
        cols: u16,
    },
}

pub fn parse_client_binary(bytes: &[u8]) -> Result<ClientBinary, FrameError> {
    let Some(&kind) = bytes.first() else {
        return Err(FrameError::new("invalid_request", "empty binary frame"));
    };
    let Some(&id_len) = bytes.get(1) else {
        return Err(FrameError::new(
            "invalid_request",
            "binary frame is truncated",
        ));
    };
    let id_len = id_len as usize;
    let id_end = 2 + id_len;
    let Some(id_bytes) = bytes.get(2..id_end) else {
        return Err(FrameError::new(
            "invalid_request",
            "binary frame is truncated",
        ));
    };
    let Ok(terminal_id) = String::from_utf8(id_bytes.to_vec()) else {
        return Err(FrameError::new(
            "invalid_request",
            "terminal id is not UTF-8",
        ));
    };
    let tail = &bytes[id_end..];
    match kind {
        KIND_INPUT => Ok(ClientBinary::Input {
            terminal_id,
            data: tail.to_vec(),
        }),
        KIND_RESIZE => {
            if tail.len() < 4 {
                return Err(FrameError::new(
                    "invalid_request",
                    "resize frame needs rows and cols",
                ));
            }
            Ok(ClientBinary::Resize {
                terminal_id,
                rows: u16::from_be_bytes([tail[0], tail[1]]),
                cols: u16::from_be_bytes([tail[2], tail[3]]),
            })
        }
        other => Err(FrameError::new(
            "invalid_request",
            format!("unknown binary frame kind 0x{other:02x}"),
        )),
    }
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Controller => "controller",
        Role::Observer => "observer",
    }
}

/// Handle `{"type":"terminal_attach",...}`: consume the ticket, register the
/// role, reply `terminal_attached` with a snapshot, replay the tail from
/// `offset` and start forwarding live events as binary frames.
pub(crate) async fn handle_attach(
    state: &DaemonState,
    auth: &AuthContext,
    connection: &mut Connection,
    terminal_id: String,
    ticket: String,
    offset: u64,
) -> bool {
    let client_id = auth.identity.client_id.clone();
    let (role, snapshot) = match state.terminals.attach(&terminal_id, &client_id, &ticket) {
        Ok(attached) => attached,
        Err(error) => return connection.send_error(&api_error_frame(&error)).await,
    };
    if let Ok(events) = state.terminals.subscribe(&terminal_id) {
        let sender = connection.terminal_tx.clone();
        let id = terminal_id.clone();
        std::thread::Builder::new()
            .name(format!("ws-term-{id}"))
            .spawn(move || {
                while let Ok(event) = events.recv() {
                    let frame = event_frame(&id, &event);
                    if frame.is_empty() {
                        continue;
                    }
                    if sender.send((id.clone(), frame)).is_err() {
                        break;
                    }
                }
            })
            .ok();
    }
    let attached = ServerFrame::TerminalAttached(TerminalAttachedFrame {
        terminal_id: terminal_id.clone(),
        role: role_name(role).to_string(),
        snapshot: serde_json::to_value(&snapshot).unwrap_or(Value::Null),
    });
    if !connection.send_text(&attached.to_text()).await {
        return false;
    }
    connection
        .attached_terminals
        .insert(terminal_id.clone(), role);
    // Reconnect: replay the raw tail from the requested offset (seq 0 marks
    // replayed bytes; live chunks start at seq 1).
    match state.terminals.replay(&terminal_id, offset) {
        Ok(read) if !read.data.is_empty() => {
            let frame = encode_output(&terminal_id, 0, &read.data);
            connection.send_binary(frame).await
        }
        Ok(_) => true,
        Err(error) => connection.send_error(&api_error_frame(&error)).await,
    }
}

/// Handle `{"type":"terminal_detach",...}`.
pub(crate) async fn handle_detach(
    state: &DaemonState,
    auth: &AuthContext,
    connection: &mut Connection,
    terminal_id: String,
) -> bool {
    connection.attached_terminals.remove(&terminal_id);
    let _ = state
        .terminals
        .detach(&terminal_id, &auth.identity.client_id);
    let frame = ServerFrame::TerminalDetached(TerminalDetachedFrame { terminal_id });
    connection.send_text(&frame.to_text()).await
}

/// Handle one binary frame: input/resize are controller-only.
pub(crate) async fn handle_binary(
    state: &DaemonState,
    connection: &mut Connection,
    bytes: &[u8],
) -> bool {
    let parsed = match parse_client_binary(bytes) {
        Ok(parsed) => parsed,
        Err(error) => {
            let frame = ServerFrame::Error(ErrorFrame {
                code: error.code.to_string(),
                message: error.message,
                path: error.path,
            });
            return connection.send_text(&frame.to_text()).await;
        }
    };
    let (terminal_id, result) = match parsed {
        ClientBinary::Input { terminal_id, data } => {
            let role = connection.attached_terminals.get(&terminal_id).copied();
            if role != Some(Role::Controller) {
                let error = FrameError::new(
                    "forbidden_grant",
                    "only the terminal controller may send input",
                );
                let frame = ServerFrame::Error(ErrorFrame {
                    code: error.code.to_string(),
                    message: error.message,
                    path: None,
                });
                return connection.send_text(&frame.to_text()).await;
            }
            let result = state.terminals.write(&terminal_id, &data);
            (terminal_id, result)
        }
        ClientBinary::Resize {
            terminal_id,
            rows,
            cols,
        } => {
            let role = connection.attached_terminals.get(&terminal_id).copied();
            if role != Some(Role::Controller) {
                let error =
                    FrameError::new("forbidden_grant", "only the terminal controller may resize");
                let frame = ServerFrame::Error(ErrorFrame {
                    code: error.code.to_string(),
                    message: error.message,
                    path: None,
                });
                return connection.send_text(&frame.to_text()).await;
            }
            let result = state.terminals.resize(&terminal_id, rows, cols).map(|_| 0);
            (terminal_id, result)
        }
    };
    match result {
        Ok(_) => true,
        Err(error) => {
            let _ = terminal_id;
            connection.send_error(&api_error_frame(&error)).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_frames_round_trip_and_reject_garbage() {
        let out = encode_output("term-1", 7, b"hi");
        assert_eq!(&out[..2], &[KIND_OUTPUT, 6]);
        assert_eq!(&out[2..8], b"term-1");
        assert_eq!(u64::from_be_bytes(out[8..16].try_into().unwrap()), 7);
        assert_eq!(&out[16..], b"hi");

        let input = encode(KIND_INPUT, "term-1", b"ls\n");
        assert_eq!(
            parse_client_binary(&input).unwrap(),
            ClientBinary::Input {
                terminal_id: "term-1".into(),
                data: b"ls\n".to_vec()
            }
        );
        let resize = encode(KIND_RESIZE, "t", &[0, 24, 0, 80]);
        assert_eq!(
            parse_client_binary(&resize).unwrap(),
            ClientBinary::Resize {
                terminal_id: "t".into(),
                rows: 24,
                cols: 80
            }
        );
        assert!(parse_client_binary(&[]).is_err());
        assert!(parse_client_binary(&[KIND_INPUT, 9]).is_err());
        assert!(parse_client_binary(&[0x7f, 1, b'a']).is_err());
        assert!(parse_client_binary(&encode(KIND_RESIZE, "t", &[0, 1])).is_err());
    }
}
