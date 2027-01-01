//! PTY capture of the real TUI layout contract (spec 0028b): welcome/trust
//! layout, footer, editor newline key and clean exit inside a real terminal.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};

#[test]
fn tui_pty_captures_welcome_layout_newline_and_exit() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let editor_script = dir.path().join("pty-edit.sh");
    std::fs::write(
        &editor_script,
        "#!/bin/sh\nprintf ' FROM-EDITOR' >> \"$OMNICODE_EDITOR_FILE\"\n",
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&editor_script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::write(
        home.join("tui.toml"),
        format!("editor = \"{}\"\n", editor_script.display()),
    )
    .unwrap();

    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 30,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_omnicode"));
    command.arg("--home");
    command.arg(&home);
    command.arg("--cwd");
    command.arg(&work);
    command.env("TERM", "xterm-256color");
    command.env_remove("OMNICODE_HOME");
    command.env_remove("OMNICODE_MANAGED_CONFIG");
    command.cwd(&work);

    let mut child = pair.slave.spawn_command(command).unwrap();
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().unwrap();
    let mut writer = pair.master.take_writer().unwrap();
    let buffer = Arc::new(Mutex::new(Vec::<u8>::new()));
    let reader_buffer = buffer.clone();
    std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        while let Ok(n) = reader.read(&mut chunk) {
            if n == 0 {
                break;
            }
            reader_buffer.lock().unwrap().extend_from_slice(&chunk[..n]);
        }
    });

    let rows = std::num::NonZeroU16::new(30).unwrap();
    let cols = std::num::NonZeroU16::new(100).unwrap();
    let mut parser = vt100::Parser::new(rows, cols, 0);
    let mut consumed = 0usize;
    let pump = |parser: &mut vt100::Parser, consumed: &mut usize| -> String {
        let bytes = {
            let buffer = buffer.lock().unwrap();
            if *consumed >= buffer.len() {
                return parser.screen().contents();
            }
            let fresh = buffer[*consumed..].to_vec();
            *consumed = buffer.len();
            fresh
        };
        parser.process(&bytes);
        parser.screen().contents()
    };
    let wait_for = |parser: &mut vt100::Parser,
                    consumed: &mut usize,
                    predicate: &dyn Fn(&str) -> bool,
                    timeout: Duration|
     -> Option<String> {
        let started = Instant::now();
        loop {
            let screen = pump(parser, consumed);
            if predicate(&screen) {
                return Some(screen);
            }
            if started.elapsed() > timeout {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    };

    // First-run trust gate layout.
    let trust = wait_for(
        &mut parser,
        &mut consumed,
        &|screen| screen.contains("Trust this folder?"),
        Duration::from_secs(15),
    )
    .unwrap_or_else(|| {
        let _ = child.kill();
        panic!("trust gate did not render");
    });
    assert!(trust.contains("Trust and continue"), "{trust}");
    writer.write_all(b"\r").unwrap();
    writer.flush().unwrap();

    // Welcome + footer layout after trusting.
    let welcome = wait_for(
        &mut parser,
        &mut consumed,
        &|screen| {
            screen.contains("Welcome to Omnicode!")
                && screen.contains("Run /login or /provider")
                && screen.contains("context:")
        },
        Duration::from_secs(10),
    )
    .unwrap_or_else(|| {
        let _ = child.kill();
        panic!("welcome layout did not render");
    });
    assert!(welcome.contains("Welcome to Omnicode!"), "{welcome}");
    assert!(welcome.contains("model: not set"), "{welcome}");

    // Ctrl-G suspends the TUI, runs the configured editor and redraws the
    // edited draft.
    writer.write_all(b"\x07").unwrap();
    writer.flush().unwrap();
    let edited_by_editor = wait_for(
        &mut parser,
        &mut consumed,
        &|screen| screen.contains("FROM-EDITOR"),
        Duration::from_secs(10),
    )
    .unwrap_or_else(|| {
        let _ = child.kill();
        panic!("Ctrl-G external editor did not update the draft");
    });
    assert!(
        edited_by_editor.contains("FROM-EDITOR"),
        "{edited_by_editor}"
    );
    // Clear the draft (Ctrl-C) before the newline check.
    writer.write_all(b"\x03").unwrap();
    std::thread::sleep(Duration::from_millis(50));
    writer.flush().unwrap();

    // Ctrl-J inserts a newline instead of submitting; both draft lines stay in
    // the editor and no session is created.
    writer.write_all(b"hello").unwrap();
    writer.write_all(b"\x0a").unwrap();
    writer.write_all(b"world").unwrap();
    writer.flush().unwrap();
    let edited = wait_for(
        &mut parser,
        &mut consumed,
        &|screen| screen.contains("hello") && screen.contains("world"),
        Duration::from_secs(5),
    )
    .unwrap_or_else(|| {
        let _ = child.kill();
        panic!("editor did not render the newline draft");
    });
    assert!(edited.contains("hello"), "{edited}");
    assert!(edited.contains("world"), "{edited}");
    assert!(
        home.join("sessions").read_dir().is_err(),
        "no session created"
    );

    // Clear the draft (Ctrl-C) and exit through /exit.
    writer.write_all(b"\x03").unwrap();
    std::thread::sleep(Duration::from_millis(50));
    writer.write_all(b"/exit\r").unwrap();
    writer.flush().unwrap();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            panic!("TUI did not exit after /exit");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "TUI exited with {status}");
}
