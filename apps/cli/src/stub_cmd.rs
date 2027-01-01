//! Explicit "not available yet" handlers for parity subcommands whose
//! features land in later waves (spec 0027a R12). They parse the full argument
//! surface and exit 1 with a clear message instead of failing as an unknown
//! command.

pub fn unavailable(command: &str, feature: &str, wave: &str) -> Result<(), String> {
    Err(format!(
        "`omnicode {command}` is not available in this build yet: {feature} is planned for {wave}."
    ))
}
