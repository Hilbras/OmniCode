//! Real-PTY integration tests for the persistent PTY service core (spec
//! 0054a): lifecycle, ordering, coalescing, replay truncation and shutdown.

use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use omnicode_pty::{PtyEvent, PtyService, TerminalSpec, TerminalStatus};

const WAIT: Duration = Duration::from_secs(10);

fn shell(script: &str) -> TerminalSpec {
    TerminalSpec::new("/bin/sh").args(["-c", script])
}

fn wait_for(
    snapshot: &mut impl FnMut() -> omnicode_pty::TerminalSnapshot,
    needle: &str,
) -> omnicode_pty::TerminalSnapshot {
    let deadline = Instant::now() + WAIT;
    loop {
        let snap = snapshot();
        if snap.text.contains(needle) {
            return snap;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {needle:?} in {:?}",
            snap.text
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn spawn_write_resize_snapshot_and_close_round_trip() {
    let service = PtyService::new();
    let id = service
        .spawn(shell("printf 'hello\\n'; read line; echo \"got:$line\"; sleep 0.2").size(4, 40))
        .expect("spawn");
    assert!(id.starts_with("term-"), "{id}");
    assert_eq!(service.ids(), vec![id.clone()]);

    let mut snap = wait_for(&mut || service.snapshot(&id).expect("snapshot"), "hello");
    assert_eq!((snap.rows, snap.cols), (4, 40));
    assert!(matches!(snap.status, TerminalStatus::Running { .. }));
    assert!(snap.foreground_pgid.is_some());

    assert_eq!(service.write(&id, b"world\n").expect("write"), 6);
    wait_for(
        &mut || service.snapshot(&id).expect("snapshot"),
        "got:world",
    );

    // Resize returns the authoritative post-resize checkpoint.
    let checkpoint = service.resize(&id, 6, 50).expect("resize");
    assert!(!checkpoint.is_empty());
    snap = service.snapshot(&id).expect("snapshot");
    assert_eq!((snap.rows, snap.cols), (6, 50));
    assert!(snap.text.contains("got:world"), "{}", snap.text);
    assert!(snap.checkpoint.contains("got:world"));

    assert!(service.resize(&id, 0, 10).is_err());
    assert!(service.resize(&id, 5000, 10).is_err());

    // Idempotent close: the second call is a no-op, the terminal is gone.
    service.close(&id).expect("close");
    service.close(&id).expect("close again");
    assert!(service.snapshot(&id).is_err());
    assert!(service.ids().is_empty());
}

#[test]
fn child_exit_and_pty_eof_are_distinct_events() {
    let service = PtyService::new();
    // The child waits for input so EOF/exit are emitted after the
    // subscription is in place (events are not replayed).
    let id = service
        .spawn(shell("read line; printf done; exit 3"))
        .expect("spawn");
    let events = service.subscribe(&id).expect("subscribe");
    service.write(&id, b"go\n").expect("write");

    let mut eof = false;
    let mut exit_code = None;
    let mut output = String::new();
    let deadline = Instant::now() + WAIT;
    while (exit_code.is_none() || !eof) && Instant::now() < deadline {
        match events.recv_timeout(Duration::from_millis(100)) {
            Ok(PtyEvent::Output { data, .. }) => {
                output.push_str(&String::from_utf8_lossy(&data));
            }
            Ok(PtyEvent::Eof) => eof = true,
            Ok(PtyEvent::Exited { code }) => exit_code = Some(code),
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    assert!(eof, "EOF event seen");
    assert_eq!(exit_code, Some(Some(3)));
    assert!(output.contains("done"), "{output}");

    let snap = service.snapshot(&id).expect("snapshot");
    assert_eq!(snap.status, TerminalStatus::Exited { code: Some(3) });
    assert!(snap.eof);
    assert_eq!(snap.exit_code, Some(3));
    service.close(&id).expect("close");
}

#[test]
fn resize_is_one_ordered_command_before_later_output() {
    let service = PtyService::new();
    let id = service
        .spawn(shell("read line; printf 'after:%s\\n' \"$line\"").size(4, 20))
        .expect("spawn");
    let events = service.subscribe(&id).expect("subscribe");

    let checkpoint = service.resize(&id, 5, 30).expect("resize");
    assert!(!checkpoint.is_empty());
    assert_eq!(service.write(&id, b"ok\n").expect("write"), 3);

    let mut resized_before_output = false;
    let mut saw_resized = false;
    let mut text = String::new();
    let deadline = Instant::now() + WAIT;
    while !text.contains("after:ok") && Instant::now() < deadline {
        match events.recv_timeout(Duration::from_millis(100)) {
            Ok(PtyEvent::Resized { rows, cols }) => {
                assert_eq!((rows, cols), (5, 30));
                saw_resized = true;
            }
            Ok(PtyEvent::Output { data, .. }) => {
                if !saw_resized {
                    resized_before_output = false;
                }
                text.push_str(&String::from_utf8_lossy(&data));
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    assert!(saw_resized);
    assert!(!resized_before_output);
    assert!(text.contains("after:ok"), "{text}");
    let snap = service.snapshot(&id).expect("snapshot");
    assert_eq!((snap.rows, snap.cols), (5, 30));
    assert!(snap.text.contains("after:ok"));
    service.close(&id).expect("close");
}

#[test]
fn output_is_coalesced_and_sequence_numbers_are_ordered() {
    let service = PtyService::new();
    // The child waits for input so no output precedes the subscription
    // (events are not replayed; the stream is contiguous from its first seq).
    let id = service
        .spawn(shell(
            "stty -echo; read line; i=1; while [ $i -le 400 ]; do printf 'line%03d\\n' $i; i=$((i+1)); done; sleep 0.2",
        ))
        .expect("spawn");
    let events = service.subscribe(&id).expect("subscribe");
    service.write(&id, b"go\n").expect("write");

    let mut chunks = 0usize;
    let mut bytes = 0usize;
    let mut last_seq: Option<u64> = None;
    let deadline = Instant::now() + WAIT;
    loop {
        match events.recv_timeout(Duration::from_millis(50)) {
            Ok(PtyEvent::Output { seq, data }) => {
                if let Some(last) = last_seq {
                    assert_eq!(seq, last + 1, "sequence numbers are contiguous");
                }
                last_seq = Some(seq);
                assert!(data.len() <= 8 * 1024, "chunk {} bytes", data.len());
                bytes += data.len();
                chunks += 1;
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => {
                // Quiet: done once the screen shows the last line. (Bytes may
                // exceed 400*9 by the echo of the "go" input when the write
                // races ahead of `stty -echo`.)
                if service
                    .snapshot(&id)
                    .expect("snapshot")
                    .text
                    .contains("line400")
                {
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
        assert!(
            Instant::now() < deadline,
            "timed out, {bytes} bytes in {chunks} chunks"
        );
    }
    let snap = service.snapshot(&id).expect("snapshot");
    assert!(snap.text.contains("line400"), "{}", snap.text);
    // The PTY translates \n to \r\n (ONLCR): each line arrives as 9 bytes.
    assert!(bytes >= 400 * 9, "every byte delivered (got {bytes})");
    assert!(chunks < 400, "output coalesced into {chunks} chunks");
    service.close(&id).expect("close");
}

#[test]
fn replay_tail_reports_offsets_and_truncation() {
    let service = PtyService::new();
    let id = service
        .spawn(shell("head -c 300000 /dev/zero | tr '\\0' 'a'; sleep 0.2"))
        .expect("spawn");
    let deadline = Instant::now() + WAIT;
    loop {
        let snap = service.snapshot(&id).expect("snapshot");
        if snap.replay_end_offset >= 300_000 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "replay end {}",
            snap.replay_end_offset
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let snap = service.snapshot(&id).expect("snapshot");
    assert!(snap.replay_truncated, "tail dropped older bytes");
    assert!(snap.replay_start_offset > 0);
    let from_start = service.replay_from(&id, 0).expect("replay");
    assert!(from_start.truncated);
    assert_eq!(from_start.start_offset, snap.replay_start_offset);
    assert_eq!(from_start.next_offset, snap.replay_end_offset);
    assert_eq!(
        from_start.data.len() as u64,
        snap.replay_end_offset - snap.replay_start_offset
    );
    let tail = service
        .replay_from(&id, snap.replay_end_offset)
        .expect("replay");
    assert!(tail.data.is_empty());
    service.close(&id).expect("close");
}

#[test]
fn row_reads_are_bounded_and_title_precedence_holds() {
    let service = PtyService::new();
    let id = service
        .spawn(shell(
            "printf '\\033]2;vt-title\\007'; i=1; while [ $i -le 50 ]; do printf 'row%02d\\n' $i; i=$((i+1)); done; sleep 0.5",
        ).size(10, 20))
        .expect("spawn");
    let mut snap = wait_for(&mut || service.snapshot(&id).expect("snapshot"), "row50");
    assert_eq!(snap.vt_title.as_deref(), Some("vt-title"));
    assert_eq!(snap.title.as_deref(), Some("vt-title"));
    assert!(snap.replay_end_offset > 0);

    // User rename wins; clearing it falls back to the VT title.
    assert_eq!(
        service
            .set_user_title(&id, Some("mine".into()))
            .expect("title")
            .as_deref(),
        Some("mine")
    );
    snap = service.snapshot(&id).expect("snapshot");
    assert_eq!(snap.title.as_deref(), Some("mine"));
    assert_eq!(snap.vt_title.as_deref(), Some("vt-title"));
    assert_eq!(
        service.set_user_title(&id, None).expect("title").as_deref(),
        Some("vt-title")
    );

    // Row reads are bounded by the requested count and by the frame cap.
    let page = service.rows(&id, 0, Some(5)).expect("rows");
    assert_eq!(page.total, 10);
    assert_eq!(page.rows.len(), 5);
    assert!(page.truncated);
    assert!(page.rows[0].starts_with("row"), "{:?}", page.rows[0]);
    let rest = service.rows(&id, 5, Some(5)).expect("rows");
    assert_eq!(rest.rows.len(), 5);
    assert!(!rest.truncated);
    let all = service.rows(&id, 0, Some(usize::MAX)).expect("rows");
    assert!(all.rows.len() <= 10);
    let beyond = service.rows(&id, 100, Some(5)).expect("rows");
    assert!(beyond.rows.is_empty());
    assert!(!beyond.truncated);
    service.close(&id).expect("close");
}

#[test]
fn shutdown_is_idempotent_and_backpressure_is_reported() {
    let service = PtyService::new();
    let a = service.spawn(shell("sleep 30")).expect("spawn");
    let b = service.spawn(shell("sleep 30")).expect("spawn");

    // A child that never reads fills the writer queue: Backpressure, not a
    // blocking call.
    let chunk = vec![b'x'; 64 * 1024];
    let mut pressured = false;
    for _ in 0..64 {
        match service.write(&a, &chunk) {
            Ok(_) => {}
            Err(omnicode_pty::PtyError::Backpressure) => {
                pressured = true;
                break;
            }
            Err(other) => panic!("unexpected error: {other}"),
        }
    }
    assert!(pressured, "writer queue reported backpressure");

    service.close(&a).expect("close");
    service.shutdown();
    service.shutdown();
    assert!(service.ids().is_empty());
    assert!(service.snapshot(&b).is_err());
}
