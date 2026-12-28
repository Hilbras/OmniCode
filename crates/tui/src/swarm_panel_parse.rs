//! Result XML row parser for the live swarm panel (old tag-stack tolerant
//! parser for `<agent_swarm_result>` + legacy `[agent N]` blocks).

pub(super) struct ParsedRow {
    /// 1-based member index (explicit `index` attr when present, else tag
    /// order, matching old `parseAgentSwarmXmlResultStatuses`).
    pub(super) index: usize,
    pub(super) outcome: String,
    pub(super) body: String,
}

fn parse_attrs(attrs: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let bytes = attrs.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            break;
        }
        let key = attrs[key_start..i].to_string();
        i += 1;
        if i >= bytes.len() || bytes[i] != b'"' {
            break;
        }
        i += 1;
        let value_start = i;
        while i < bytes.len() && bytes[i] != b'"' {
            i += 1;
        }
        let value = attrs[value_start..i].to_string();
        out.insert(key, value);
        i = (i + 1).min(bytes.len());
    }
    out
}

pub(super) fn parse_result_rows(output: &str) -> Vec<ParsedRow> {
    let xml = parse_xml_rows(output);
    if !xml.is_empty() {
        return xml;
    }
    parse_legacy_rows(output)
}

fn parse_xml_rows(output: &str) -> Vec<ParsedRow> {
    let mut rows = Vec::new();
    let mut rest = output;
    let mut tag_index = 0usize;
    while let Some(start) = rest.find("<subagent") {
        let after = &rest[start + "<subagent".len()..];
        let Some(tag_end_rel) = after.find('>') else {
            break;
        };
        let attrs = parse_attrs(&after[..tag_end_rel]);
        let body_start = &after[tag_end_rel + 1..];
        let Some(close) = body_start.find("</subagent>") else {
            break;
        };
        tag_index += 1;
        let outcome = attrs.get("outcome").cloned().unwrap_or_default();
        if matches!(
            outcome.as_str(),
            "completed" | "failed" | "aborted" | "cancelled"
        ) {
            let explicit = attrs
                .get("index")
                .and_then(|value| value.parse::<usize>().ok())
                .filter(|index| *index > 0);
            rows.push(ParsedRow {
                index: explicit.unwrap_or(tag_index),
                outcome,
                body: body_start[..close].to_string(),
            });
        }
        rest = &body_start[close + "</subagent>".len()..];
    }
    rows
}

fn parse_legacy_rows(output: &str) -> Vec<ParsedRow> {
    let mut rows = Vec::new();
    let mut rest = output;
    while let Some(start) = rest.find("\n[agent ") {
        let after = &rest[start + "\n[agent ".len()..];
        let Some(end_bracket) = after.find(']') else {
            break;
        };
        let Ok(index) = after[..end_bracket].trim().parse::<usize>() else {
            rest = &after[end_bracket + 1..];
            continue;
        };
        if index == 0 {
            rest = &after[end_bracket + 1..];
            continue;
        }
        let block_rest = &after[end_bracket + 1..];
        let next = block_rest.find("\n[agent ").unwrap_or(block_rest.len());
        let block = &block_rest[..next];
        let outcome = block
            .lines()
            .find_map(|line| line.strip_prefix("status: ").map(str::trim))
            .unwrap_or("");
        if matches!(outcome, "completed" | "failed" | "aborted" | "cancelled") {
            let body = if outcome == "completed" {
                block
                    .split_once("\n[summary]\n")
                    .map(|(_, text)| text.to_string())
                    .unwrap_or_default()
            } else if outcome == "failed" {
                block
                    .split_once("subagent error:")
                    .map(|(_, text)| text.trim().to_string())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            rows.push(ParsedRow {
                index,
                outcome: outcome.to_string(),
                body,
            });
        }
        rest = &block_rest[next..];
    }
    rows
}
