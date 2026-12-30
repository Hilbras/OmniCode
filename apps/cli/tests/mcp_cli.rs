//! CLI `mcp` subcommands (spec 0030c): add/list/test/enable/disable/remove.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;

use serde_json::{Value, json};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_omnicode"))
}

fn read_request(stream: &mut std::net::TcpStream) -> Option<(String, String)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut head_end = None;
    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if head_end.is_none() {
            head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
        }
        if let Some(end) = head_end {
            let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
            let cl = head
                .lines()
                .find_map(|line| {
                    line.strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            if buf.len() >= end + cl {
                return Some((
                    String::from_utf8_lossy(&buf[..end]).to_string(),
                    String::from_utf8_lossy(&buf[end..end + cl]).to_string(),
                ));
            }
        }
    }
    None
}

fn serve_mcp() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Some((head, body)) = read_request(&mut stream) else {
                continue;
            };
            let _ = head;
            let value: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let method = value.get("method").and_then(Value::as_str).unwrap_or("");
            let id = value.get("id").cloned().unwrap_or(json!(1));
            let (status, payload) = match method {
                "initialize" => (
                    200,
                    json!({"jsonrpc": "2.0", "id": id, "result": {
                        "protocolVersion": "2025-06-18",
                        "capabilities": {"tools": {}},
                        "serverInfo": {"name": "cli-mock", "version": "1.0"}
                    }}),
                ),
                "tools/list" => (
                    200,
                    json!({"jsonrpc": "2.0", "id": id, "result": {"tools": [
                        {"name": "echo", "description": "echo", "inputSchema": {"type": "object"}}
                    ]}}),
                ),
                "ping" => (200, json!({"jsonrpc": "2.0", "id": id, "result": {}})),
                _ => (202, Value::Null),
            };
            let body = if payload.is_null() {
                String::new()
            } else {
                payload.to_string()
            };
            let reason = if status == 200 { "OK" } else { "Accepted" };
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    format!("http://{addr}/mcp")
}

fn run(home: &std::path::Path, args: &[&str]) -> std::process::Output {
    let mut command = bin();
    command.arg("--home").arg(home).args(args);
    command.output().unwrap()
}

#[test]
fn cli_mcp_add_list_test_toggle_remove() {
    let url = serve_mcp();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();

    let out = run(
        &home,
        &[
            "mcp",
            "add",
            "demo",
            "--url",
            &url,
            "--allow-private-network",
        ],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("Added MCP server \"demo\"."));

    let out = run(
        &home,
        &[
            "mcp",
            "add",
            "local",
            "--command",
            "npx",
            "--arg",
            "-y",
            "--arg",
            "srv",
        ],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(
        &home,
        &[
            "mcp",
            "add",
            "oauth",
            "--url",
            "https://mcp.example.com/mcp",
            "--auth",
            "oauth",
        ],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let out = run(&home, &["mcp", "list"]);
    let list = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        list.contains(&format!("demo\thttp\tenabled\t-\t{url}")),
        "{list}"
    );
    assert!(
        list.contains("local\tstdio\tenabled\t-\tnpx -y srv"),
        "{list}"
    );
    assert!(
        list.contains("oauth\thttp\tenabled\toauth\thttps://mcp.example.com/mcp"),
        "{list}"
    );

    let out = run(&home, &["mcp", "test", "demo"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains("Connected to MCP server \"demo\" (1 tool(s), ping ok)."),
        "{stdout}"
    );

    let out = run(&home, &["mcp", "disable", "demo"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("Disabled MCP server \"demo\"."));
    let out = run(&home, &["mcp", "list"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("demo\thttp\tdisabled\t-\t"));
    let out = run(&home, &["mcp", "enable", "demo"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("Enabled MCP server \"demo\"."));

    let out = run(&home, &["mcp", "remove", "demo"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("Removed MCP server \"demo\"."));
    let out = run(&home, &["mcp", "list"]);
    assert!(!String::from_utf8_lossy(&out.stdout).contains("demo\t"));
    let out = run(&home, &["mcp", "remove", "demo"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not found"));

    // Validation errors.
    let out = run(&home, &["mcp", "add", "bad"]);
    assert!(!out.status.success());
    let out = run(
        &home,
        &["mcp", "add", "bad2", "--url", &url, "--command", "npx"],
    );
    assert!(!out.status.success());
    let out = run(
        &home,
        &["mcp", "add", "bad3", "--url", &url, "--auth", "bogus"],
    );
    assert!(!out.status.success());
    let out = run(&home, &["mcp", "test", "missing"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not found"));
}
