//! Tool naming for MCP tools: `mcp__<server>__<tool>`, max 64 chars, stable hash suffix.

/// Maximum tool name length (OpenAI-compatible).
pub const MAX_TOOL_NAME: usize = 64;

/// Build the canonical MCP tool name. If over `MAX_TOOL_NAME`, truncate and
/// append `_<8-hex-fnv>` so collisions stay stable across sessions.
pub fn tool_name(server: &str, tool: &str) -> String {
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    let s = clean(server);
    let t = clean(tool);
    let full = format!("mcp__{s}__{t}");
    if full.len() <= MAX_TOOL_NAME {
        return full;
    }
    let hash = fnv1a_hex(&full);
    let keep = MAX_TOOL_NAME - 1 - 8;
    let mut out = full.chars().take(keep).collect::<String>();
    out.push('_');
    out.push_str(&hash);
    out
}

/// Whether a name is an MCP-bridged tool.
pub fn is_mcp_tool_name(name: &str) -> bool {
    name.starts_with("mcp__")
}

/// Split an MCP tool name back into `(server, tool)` (best effort).
pub fn split_tool_name(name: &str) -> Option<(String, String)> {
    let rest = name.strip_prefix("mcp__")?;
    let (server, tool) = rest.split_once("__")?;
    Some((server.to_string(), tool.to_string()))
}

fn fnv1a_hex(s: &str) -> String {
    let mut hash: u32 = 0x811c9dc5;
    for b in s.as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(0x01000193);
    }
    format!("{hash:08x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_prefixed_and_short() {
        assert_eq!(
            tool_name("github", "list_issues"),
            "mcp__github__list_issues"
        );
        assert!(is_mcp_tool_name("mcp__x__y"));
        assert_eq!(
            split_tool_name("mcp__x__y").unwrap(),
            ("x".into(), "y".into())
        );
        let long = tool_name("very_long_server_name_here", &"t".repeat(80));
        assert!(long.len() <= MAX_TOOL_NAME, "{} {}", long.len(), long);
        assert_eq!(
            long,
            tool_name("very_long_server_name_here", &"t".repeat(80)),
            "stable"
        );
        assert!(
            tool_name("srv", "a/b c")
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        );
    }
}
