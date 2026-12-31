//! The PTY service (spec 0054a): one actor thread, one reader thread, one
//! writer thread and one waiter thread per terminal. The VT parser lives on
//! the actor thread only (`actor.rs`); all queues are bounded by bytes.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::actor::{ActorState, Cmd, actor_loop};
use crate::error::{PtyError, io};
use crate::limits::{MAX_COLS, MAX_ROWS, READ_CHUNK, ROW_READ_DEFAULT, WRITER_QUEUE_BYTES};
use crate::queue::ByteQueue;
use crate::replay::ReplayRead;
use crate::snapshot::{TerminalRows, TerminalSnapshot};
use crate::terminal::{PtyEvent, TerminalId, TerminalSpec};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

struct TerminalEntry {
    tx: Sender<Cmd>,
    writer: Arc<ByteQueue>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    threads: Mutex<Vec<JoinHandle<()>>>,
    closed: AtomicBool,
}

/// Owns every terminal of the process.
pub struct PtyService {
    terminals: Mutex<HashMap<TerminalId, TerminalEntry>>,
    next: AtomicU64,
}

impl Default for PtyService {
    fn default() -> Self {
        Self::new()
    }
}

impl PtyService {
    pub fn new() -> Self {
        Self {
            terminals: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
        }
    }

    /// Start a terminal; returns its identity (never a PID).
    pub fn spawn(&self, spec: TerminalSpec) -> Result<TerminalId, PtyError> {
        let rows = spec.rows.clamp(1, MAX_ROWS);
        let cols = spec.cols.clamp(1, MAX_COLS);
        let scrollback = spec.scrollback.max(1);
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(io)?;
        let mut command = CommandBuilder::new(&spec.command);
        for arg in &spec.args {
            command.arg(arg);
        }
        if let Some(cwd) = &spec.cwd {
            command.cwd(cwd);
        }
        for (key, value) in &spec.env {
            command.env(key, value);
        }
        let mut child = pair.slave.spawn_command(command).map_err(io)?;
        drop(pair.slave);
        let pid = child.process_id();
        let killer = child.clone_killer();
        let reader = pair.master.try_clone_reader().map_err(io)?;
        let writer = pair.master.take_writer().map_err(io)?;
        let master: Arc<Mutex<Box<dyn MasterPty + Send>>> = Arc::new(Mutex::new(pair.master));

        let id = format!("term-{}", self.next.fetch_add(1, Ordering::SeqCst));
        let created_at_ms = now_ms();
        let (tx, rx) = mpsc::channel::<Cmd>();
        let state = ActorState::new(
            id.clone(),
            spec.clone(),
            created_at_ms,
            pid,
            rows,
            cols,
            scrollback,
            master,
        );
        let actor = std::thread::Builder::new()
            .name(format!("pty-actor-{id}"))
            .spawn(move || actor_loop(state, rx))
            .map_err(io)?;

        let read_tx = tx.clone();
        let reader_thread = std::thread::Builder::new()
            .name(format!("pty-reader-{id}"))
            .spawn(move || {
                let mut reader = reader;
                let mut buffer = vec![0u8; READ_CHUNK];
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) | Err(_) => {
                            let _ = read_tx.send(Cmd::Eof);
                            break;
                        }
                        Ok(n) => {
                            if read_tx.send(Cmd::Output(buffer[..n].to_vec())).is_err() {
                                break;
                            }
                        }
                    }
                }
            })
            .map_err(io)?;

        let queue = Arc::new(ByteQueue::new(WRITER_QUEUE_BYTES));
        let write_queue = queue.clone();
        let writer_thread = std::thread::Builder::new()
            .name(format!("pty-writer-{id}"))
            .spawn(move || {
                let mut writer = writer;
                while let Some(chunk) = write_queue.pop_blocking() {
                    if writer.write_all(&chunk).is_err() || writer.flush().is_err() {
                        break;
                    }
                }
            })
            .map_err(io)?;

        let exit_tx = tx.clone();
        let waiter = std::thread::Builder::new()
            .name(format!("pty-waiter-{id}"))
            .spawn(move || {
                let code = child.wait().ok().map(|status| status.exit_code() as i32);
                let _ = exit_tx.send(Cmd::Exit(code));
            })
            .map_err(io)?;

        let entry = TerminalEntry {
            tx,
            writer: queue,
            killer: Mutex::new(killer),
            threads: Mutex::new(vec![actor, reader_thread, writer_thread, waiter]),
            closed: AtomicBool::new(false),
        };
        self.terminals
            .lock()
            .map_err(|_| io("terminal table poisoned"))?
            .insert(id.clone(), entry);
        Ok(id)
    }

    fn with_entry<T>(
        &self,
        id: &str,
        f: impl FnOnce(&TerminalEntry) -> Result<T, PtyError>,
    ) -> Result<T, PtyError> {
        let terminals = self
            .terminals
            .lock()
            .map_err(|_| io("terminal table poisoned"))?;
        let entry = terminals
            .get(id)
            .ok_or_else(|| PtyError::NotFound(id.to_string()))?;
        if entry.closed.load(Ordering::SeqCst) {
            return Err(PtyError::Closed(id.to_string()));
        }
        f(entry)
    }

    /// Queue input for the child; a full queue is `Backpressure`.
    pub fn write(&self, id: &str, data: &[u8]) -> Result<usize, PtyError> {
        self.with_entry(id, |entry| {
            let accepted = entry.writer.push(data);
            if accepted == 0 && !data.is_empty() {
                return Err(PtyError::Backpressure);
            }
            Ok(accepted)
        })
    }

    fn ask<T>(&self, id: &str, build: impl FnOnce(SyncSender<T>) -> Cmd) -> Result<T, PtyError> {
        let (reply, rx) = mpsc::sync_channel::<T>(1);
        let tx = self.with_entry(id, |entry| Ok(entry.tx.clone()))?;
        tx.send(build(reply)).map_err(|_| PtyError::ActorStopped)?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| PtyError::ActorStopped)
    }

    /// Resize in one ordered actor command; returns the post-resize VT
    /// checkpoint.
    pub fn resize(&self, id: &str, rows: u16, cols: u16) -> Result<String, PtyError> {
        let (reply, rx) = mpsc::sync_channel::<Result<String, PtyError>>(1);
        let tx = self.with_entry(id, |entry| Ok(entry.tx.clone()))?;
        tx.send(Cmd::Resize { rows, cols, reply })
            .map_err(|_| PtyError::ActorStopped)?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| PtyError::ActorStopped)?
    }

    /// Owned snapshot of the terminal.
    pub fn snapshot(&self, id: &str) -> Result<TerminalSnapshot, PtyError> {
        self.ask(id, |reply| Cmd::Snapshot { reply })
    }

    /// Bounded read of visible rows starting at `start`.
    pub fn rows(
        &self,
        id: &str,
        start: usize,
        count: Option<usize>,
    ) -> Result<TerminalRows, PtyError> {
        let count = count.unwrap_or(ROW_READ_DEFAULT);
        self.ask(id, |reply| Cmd::Rows {
            start,
            count,
            reply,
        })
    }

    /// Rename the terminal (user title wins over OSC 0/2); returns the
    /// effective title.
    pub fn set_user_title(
        &self,
        id: &str,
        title: Option<String>,
    ) -> Result<Option<String>, PtyError> {
        self.ask(id, |reply| Cmd::SetUserTitle { title, reply })
    }

    /// Read the raw replay tail from an absolute byte offset; an offset older
    /// than the tail reports `truncated` with the oldest kept bytes.
    pub fn replay_from(&self, id: &str, offset: u64) -> Result<ReplayRead, PtyError> {
        self.ask(id, |reply| Cmd::Replay { offset, reply })
    }

    /// Subscribe to the ordered event stream (from the next command on).
    pub fn subscribe(&self, id: &str) -> Result<Receiver<PtyEvent>, PtyError> {
        let (tx, rx) = mpsc::channel::<PtyEvent>();
        let send = self.with_entry(id, |entry| Ok(entry.tx.clone()))?;
        send.send(Cmd::Subscribe(tx))
            .map_err(|_| PtyError::ActorStopped)?;
        Ok(rx)
    }

    /// Terminal ids currently owned by the service.
    pub fn ids(&self) -> Vec<TerminalId> {
        self.terminals
            .lock()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Close a terminal: kill the child, stop the actor, join every worker.
    /// Idempotent: closing an unknown or already closed id returns `Ok`.
    pub fn close(&self, id: &str) -> Result<(), PtyError> {
        let entry = self
            .terminals
            .lock()
            .map_err(|_| io("terminal table poisoned"))?
            .remove(id);
        let Some(entry) = entry else {
            return Ok(());
        };
        entry.closed.store(true, Ordering::SeqCst);
        if let Ok(mut killer) = entry.killer.lock() {
            let _ = killer.kill();
        }
        entry.writer.close();
        drop(entry.tx);
        let threads = entry
            .threads
            .lock()
            .map(|mut threads| std::mem::take(&mut *threads))
            .unwrap_or_default();
        for thread in threads {
            let _ = thread.join();
        }
        Ok(())
    }

    /// Close every terminal (idempotent).
    pub fn shutdown(&self) {
        let ids = self.ids();
        for id in ids {
            let _ = self.close(&id);
        }
    }
}
