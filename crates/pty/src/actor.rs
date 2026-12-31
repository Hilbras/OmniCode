//! The actor of one terminal (spec 0054a R3–R6): owns the VT parser, the
//! replay tail, the pending coalescing buffer and the subscriber list. All
//! parser work happens here and nowhere else.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{MasterPty, PtySize};

use crate::error::{PtyError, io};
use crate::limits::{
    COALESCE_BYTES, COALESCE_MS, FRAME_MAX_ROWS, MAX_COLS, MAX_ROWS, ROW_READ_MAX_BYTES,
};
use crate::replay::{ReplayRead, ReplayTail};
use crate::snapshot::{TerminalRows, TerminalSnapshot};
use crate::terminal::{PtyEvent, TerminalSpec, TerminalStatus};
use crate::vt::Vt;

pub(crate) enum Cmd {
    Output(Vec<u8>),
    Resize {
        rows: u16,
        cols: u16,
        reply: SyncSender<Result<String, PtyError>>,
    },
    Eof,
    Exit(Option<i32>),
    Snapshot {
        reply: SyncSender<TerminalSnapshot>,
    },
    Rows {
        start: usize,
        count: usize,
        reply: SyncSender<TerminalRows>,
    },
    SetUserTitle {
        title: Option<String>,
        reply: SyncSender<Option<String>>,
    },
    Subscribe(Sender<PtyEvent>),
    Replay {
        offset: u64,
        reply: SyncSender<ReplayRead>,
    },
}

pub(crate) struct ActorState {
    id: String,
    spec: TerminalSpec,
    created_at_ms: i64,
    pid: Option<u32>,
    vt: Vt,
    replay: ReplayTail,
    pending: Vec<u8>,
    pending_since: Option<Instant>,
    seq: u64,
    eof: bool,
    exit: Option<i32>,
    last_title: Option<String>,
    subscribers: Vec<Sender<PtyEvent>>,
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
}

impl ActorState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        id: String,
        spec: TerminalSpec,
        created_at_ms: i64,
        pid: Option<u32>,
        rows: u16,
        cols: u16,
        scrollback: usize,
        master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    ) -> Self {
        Self {
            id,
            spec,
            created_at_ms,
            pid,
            vt: Vt::new(rows, cols, scrollback),
            replay: ReplayTail::default_capacity(),
            pending: Vec::new(),
            pending_since: None,
            seq: 0,
            eof: false,
            exit: None,
            last_title: None,
            subscribers: Vec::new(),
            master,
        }
    }

    fn emit(&mut self, event: PtyEvent) {
        self.subscribers.retain(|tx| tx.send(event.clone()).is_ok());
    }

    fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let data = std::mem::take(&mut self.pending);
        self.pending_since = None;
        let _ = self.vt.process(&data);
        self.emit_title_if_changed();
        self.replay.push(&data);
        self.seq += 1;
        self.emit(PtyEvent::Output {
            seq: self.seq,
            data,
        });
    }

    fn emit_title_if_changed(&mut self) {
        let title = self.vt.effective_title();
        if title != self.last_title {
            self.last_title = title.clone();
            self.emit(PtyEvent::Title { title });
        }
    }

    fn snapshot(&self) -> TerminalSnapshot {
        let (cursor_row, cursor_col) = self.vt.cursor();
        let status = match self.exit {
            Some(code) => TerminalStatus::Exited { code: Some(code) },
            None => TerminalStatus::Running { pid: self.pid },
        };
        let foreground_pgid = self
            .master
            .lock()
            .ok()
            .and_then(|master| master.process_group_leader());
        TerminalSnapshot {
            id: self.id.clone(),
            command: self.spec.command.clone(),
            args: self.spec.args.clone(),
            cwd: self.spec.cwd.as_ref().map(|cwd| cwd.display().to_string()),
            created_at_ms: self.created_at_ms,
            rows: self.vt.rows(),
            cols: self.vt.cols(),
            cursor_row,
            cursor_col,
            text: self.vt.plain_text(),
            checkpoint: self.vt.checkpoint(),
            replay_start_offset: self.replay.start_offset(),
            replay_end_offset: self.replay.end_offset(),
            replay_truncated: self.replay.start_offset() > 0,
            vt_title: self.vt.vt_title().map(str::to_string),
            user_title: self.vt.user_title().map(str::to_string),
            title: self.vt.effective_title(),
            foreground_pgid,
            status,
            eof: self.eof,
            exit_code: self.exit,
        }
    }

    fn rows(&self, start: usize, count: usize) -> TerminalRows {
        let all = self.vt.row_texts();
        let total = all.len();
        let start = start.min(total);
        let wanted = count.min(FRAME_MAX_ROWS);
        let mut rows = Vec::new();
        let mut bytes = 0usize;
        let mut truncated = false;
        for row in all.iter().skip(start).take(wanted) {
            let add = row.len() + 1;
            if bytes + add > ROW_READ_MAX_BYTES {
                truncated = true;
                break;
            }
            bytes += add;
            rows.push(row.clone());
        }
        if start + rows.len() < total {
            truncated = true;
        }
        TerminalRows {
            start,
            total,
            rows,
            truncated,
            bytes,
        }
    }

    fn handle(&mut self, cmd: Cmd) {
        if !matches!(cmd, Cmd::Output(_)) {
            self.flush();
        }
        match cmd {
            Cmd::Output(data) => {
                if self.pending.is_empty() {
                    self.pending_since = Some(Instant::now());
                }
                self.pending.extend_from_slice(&data);
                if self.pending.len() >= COALESCE_BYTES {
                    self.flush();
                }
            }
            Cmd::Resize { rows, cols, reply } => {
                let result = self.resize(rows, cols);
                let _ = reply.send(result);
            }
            Cmd::Eof => {
                self.eof = true;
                self.emit(PtyEvent::Eof);
            }
            Cmd::Exit(code) => {
                self.exit = Some(code.unwrap_or(-1));
                self.emit(PtyEvent::Exited { code });
            }
            Cmd::Snapshot { reply } => {
                let _ = reply.send(self.snapshot());
            }
            Cmd::Rows {
                start,
                count,
                reply,
            } => {
                let _ = reply.send(self.rows(start, count));
            }
            Cmd::SetUserTitle { title, reply } => {
                self.vt.set_user_title(title);
                self.emit_title_if_changed();
                let _ = reply.send(self.vt.effective_title());
            }
            Cmd::Subscribe(tx) => self.subscribers.push(tx),
            Cmd::Replay { offset, reply } => {
                let _ = reply.send(self.replay.read_from(offset));
            }
        }
    }

    /// Resize the PTY and the VT in one ordered step; the reply carries the
    /// authoritative post-resize checkpoint before any later output.
    fn resize(&mut self, rows: u16, cols: u16) -> Result<String, PtyError> {
        if rows == 0 || cols == 0 || rows > MAX_ROWS || cols > MAX_COLS {
            return Err(PtyError::InvalidSize { rows, cols });
        }
        let size = PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        };
        if let Ok(master) = self.master.lock() {
            master.resize(size).map_err(io)?;
        }
        self.vt.resize(rows, cols);
        self.emit(PtyEvent::Resized { rows, cols });
        Ok(self.vt.checkpoint())
    }
}

pub(crate) fn actor_loop(mut state: ActorState, rx: Receiver<Cmd>) {
    loop {
        let cmd = match state.pending_since {
            Some(since) => {
                let deadline = since + Duration::from_millis(COALESCE_MS);
                let now = Instant::now();
                if deadline <= now {
                    state.flush();
                    continue;
                }
                match rx.recv_timeout(deadline - now) {
                    Ok(cmd) => Some(cmd),
                    Err(RecvTimeoutError::Timeout) => {
                        state.flush();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        state.flush();
                        break;
                    }
                }
            }
            None => match rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => break,
            },
        };
        if let Some(cmd) = cmd {
            state.handle(cmd);
        }
    }
}
