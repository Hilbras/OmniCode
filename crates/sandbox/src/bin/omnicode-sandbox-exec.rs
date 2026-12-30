//! Helper launched inside a bubblewrap sandbox to apply Landlock and exec the
//! shell: `omnicode-sandbox-exec --spec <hex> -- <program> [args...]`.

#[cfg(unix)]
use std::os::unix::process::CommandExt;

use omnicode_sandbox::linux::spec::{decode_hex, decode_prepared_landlock};

fn fail(message: &str, code: i32) -> ! {
    eprintln!("omnicode-sandbox-exec: {message}");
    std::process::exit(code);
}

#[cfg(not(unix))]
fn main() {
    fail("Sandbox helper requires Linux", 1);
}

#[cfg(unix)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 || args[0] != "--spec" || args[2] != "--" {
        fail(
            "usage: omnicode-sandbox-exec --spec <hex> -- <program> [args...]",
            2,
        );
    }
    let bytes = match decode_hex(&args[1]) {
        Ok(bytes) => bytes,
        Err(err) => fail(&format!("invalid spec: {err}"), 125),
    };
    let plan = match decode_prepared_landlock(&bytes) {
        Ok(plan) => plan,
        Err(err) => fail(&format!("invalid spec: {err}"), 125),
    };
    if let Err(errno) = plan.apply_raw() {
        fail(
            &format!("landlock: {}", std::io::Error::from_raw_os_error(errno)),
            126,
        );
    }
    let program = &args[3];
    let err = std::process::Command::new(program).args(&args[4..]).exec();
    fail(&format!("exec {program}: {err}"), 127);
}
