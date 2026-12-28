//! Pinned plugin limits (spec 0024b).

/// Host version checked against `engines.omnicode`.
pub const HOST_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Default hook timeout when omitted in a plugin rule.
pub const fn default_timeout_secs() -> u64 {
    30
}
/// Maximum bytes for one instruction field (inline or file).
pub const MAX_INSTRUCTION_BYTES: usize = 32 * 1024;
/// Maximum bytes of plugin instructions injected across all plugins per prompt.
pub const MAX_TOTAL_INSTRUCTION_BYTES: usize = 64 * 1024;
/// Maximum command description length (chars).
pub const MAX_COMMAND_DESCRIPTION_CHARS: usize = 240;
/// Maximum command body bytes.
pub const MAX_COMMAND_BODY_BYTES: usize = 64 * 1024;
/// Maximum commands per plugin.
pub const MAX_COMMANDS_PER_PLUGIN: usize = 128;
/// Maximum hooks per plugin.
pub const MAX_HOOKS_PER_PLUGIN: usize = 64;
/// Maximum instruction files per plugin.
pub const MAX_INSTRUCTION_FILES: usize = 16;
/// Plugin id pattern: `[a-z0-9][a-z0-9_-]{0,63}`.
pub const PLUGIN_NAME_MAX: usize = 64;
