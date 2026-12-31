//! Terminal service of the daemon (spec 0054b): wraps the PTY service with
//! controller/observer roles and single-use attach tickets, mapping PTY
//! errors onto the API error table.

use std::collections::HashMap;
use std::sync::Mutex;

use omnicode_pty::{
    AttachTickets, PtyError, PtyService, ReplayRead, Role, Roles, TICKET_TTL_MS, TerminalRows,
    TerminalSnapshot, TerminalSpec,
};

use crate::error::{ApiError, ApiErrorCode};
use crate::state::now_ms;

fn map_pty(error: PtyError) -> ApiError {
    match error {
        PtyError::NotFound(id) => {
            ApiError::new(ApiErrorCode::NotFound, format!("terminal '{id}' not found"))
        }
        PtyError::Closed(id) => {
            ApiError::new(ApiErrorCode::Conflict, format!("terminal '{id}' is closed"))
        }
        PtyError::Backpressure => ApiError::new(
            ApiErrorCode::Conflict,
            "terminal input queue is full; retry after the child reads",
        ),
        PtyError::InvalidSize { rows, cols } => ApiError::new(
            ApiErrorCode::InvalidRequest,
            format!("invalid terminal size {rows}x{cols}"),
        ),
        other => ApiError::new(ApiErrorCode::Internal, other.to_string()),
    }
}

/// Owns every terminal, the attach tickets and the role table.
#[derive(Default)]
pub struct TerminalService {
    pty: PtyService,
    tickets: AttachTickets,
    roles: Mutex<HashMap<String, Roles>>,
}

impl TerminalService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn spawn(&self, spec: TerminalSpec) -> Result<TerminalSnapshot, ApiError> {
        let id = self.pty.spawn(spec).map_err(map_pty)?;
        if let Ok(mut roles) = self.roles.lock() {
            roles.insert(id.clone(), Roles::new());
        }
        self.pty.snapshot(&id).map_err(map_pty)
    }

    pub fn list(&self) -> Vec<TerminalSnapshot> {
        let mut ids = self.pty.ids();
        ids.sort();
        ids.iter()
            .filter_map(|id| self.pty.snapshot(id).ok())
            .collect()
    }

    pub fn snapshot(&self, id: &str) -> Result<TerminalSnapshot, ApiError> {
        self.pty.snapshot(id).map_err(map_pty)
    }

    pub fn rows(
        &self,
        id: &str,
        start: usize,
        count: Option<usize>,
    ) -> Result<TerminalRows, ApiError> {
        self.pty.rows(id, start, count).map_err(map_pty)
    }

    pub fn write(&self, id: &str, data: &[u8]) -> Result<usize, ApiError> {
        self.pty.write(id, data).map_err(map_pty)
    }

    pub fn resize(&self, id: &str, rows: u16, cols: u16) -> Result<String, ApiError> {
        self.pty.resize(id, rows, cols).map_err(map_pty)
    }

    pub fn set_title(&self, id: &str, title: Option<String>) -> Result<Option<String>, ApiError> {
        self.pty.set_user_title(id, title).map_err(map_pty)
    }

    pub fn replay(&self, id: &str, offset: u64) -> Result<ReplayRead, ApiError> {
        self.pty.replay_from(id, offset).map_err(map_pty)
    }

    /// Subscribe to the ordered PTY event stream of `id` (for WS forwarding).
    pub fn subscribe(
        &self,
        id: &str,
    ) -> Result<std::sync::mpsc::Receiver<omnicode_pty::PtyEvent>, ApiError> {
        self.pty.subscribe(id).map_err(map_pty)
    }

    /// Issue a single-use attach ticket (30 s) for `id` and `role`.
    pub fn issue_ticket(&self, id: &str, role: Role) -> Result<(String, u64), ApiError> {
        // The terminal must exist.
        self.pty.snapshot(id).map_err(map_pty)?;
        let ticket = self
            .tickets
            .issue(id, role, TICKET_TTL_MS, now_ms())
            .map_err(map_pty)?;
        Ok((ticket, TICKET_TTL_MS))
    }

    /// Consume a ticket and attach `client`; returns the granted role and a
    /// fresh snapshot (the reconnect path: snapshot + `replay` from an offset).
    pub fn attach(
        &self,
        id: &str,
        client: &str,
        ticket: &str,
    ) -> Result<(Role, TerminalSnapshot), ApiError> {
        let Some(grant) = self.tickets.consume(ticket, now_ms()) else {
            return Err(ApiError::new(
                ApiErrorCode::Unauthorized,
                "invalid, expired or already used terminal ticket",
            ));
        };
        if grant.terminal_id != id {
            return Err(ApiError::new(
                ApiErrorCode::InvalidRequest,
                "ticket was issued for another terminal",
            ));
        }
        let snapshot = self.pty.snapshot(id).map_err(map_pty)?;
        let role = match self.roles.lock() {
            Ok(mut roles) => roles
                .entry(id.to_string())
                .or_default()
                .attach(client, grant.role),
            Err(_) => grant.role,
        };
        Ok((role, snapshot))
    }

    /// Promote an attached client to controller (the previous controller
    /// becomes an observer and keeps its subscription).
    pub fn promote(&self, id: &str, client: &str) -> Result<Role, ApiError> {
        let mut roles = self
            .roles
            .lock()
            .map_err(|_| ApiError::new(ApiErrorCode::Internal, "terminal roles poisoned"))?;
        let table = roles.entry(id.to_string()).or_default();
        table.promote(client).ok_or_else(|| {
            ApiError::new(
                ApiErrorCode::NotFound,
                format!("client '{client}' is not attached to terminal '{id}'"),
            )
        })
    }

    pub fn detach(&self, id: &str, client: &str) -> Result<bool, ApiError> {
        let mut roles = self
            .roles
            .lock()
            .map_err(|_| ApiError::new(ApiErrorCode::Internal, "terminal roles poisoned"))?;
        Ok(roles.entry(id.to_string()).or_default().detach(client))
    }

    pub fn roles(&self, id: &str) -> Roles {
        self.roles
            .lock()
            .ok()
            .and_then(|roles| roles.get(id).cloned())
            .unwrap_or_default()
    }

    /// Close a terminal (idempotent: unknown ids are already closed).
    pub fn close(&self, id: &str) -> Result<(), ApiError> {
        self.pty.close(id).map_err(map_pty)?;
        if let Ok(mut roles) = self.roles.lock() {
            roles.remove(id);
        }
        Ok(())
    }
}
