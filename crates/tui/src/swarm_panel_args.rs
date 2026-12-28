//! Partial `AgentSwarm` tool-argument scanner ported from the old TUI
//! (`agentSwarmPartialPromptTemplateFromArguments`,
//! `agentSwarmPartialItemsFromArguments`, `agentSwarmPartialResumeItemsFromArguments`,
//! `countPartialJsonObjectEntries`) so the panel can render `Prompting…` and
//! pending rows while the model streams the call.

pub(super) struct PartialArgs {
    pub(super) description: Option<String>,
    pub(super) prompt_template: Option<String>,
    pub(super) items: Vec<String>,
    pub(super) resume_count: usize,
    pub(super) items_started: bool,
}

pub(super) fn parse_streaming_args(text: &str) -> PartialArgs {
    let description = partial_string_for_key(text, "description");
    let prompt_template = partial_string_for_key(text, "prompt_template");
    let items = partial_items(text);
    let resume_count = partial_resume_count(text);
    let items_started = !items.is_empty()
        || resume_count > 0
        || key_followed_by(text, "\"items\"", ':')
        || key_followed_by(text, "\"resume_agent_ids\"", ':');
    PartialArgs {
        description,
        prompt_template,
        items,
        resume_count,
        items_started,
    }
}

fn partial_string_for_key(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = find_key_value(text, &needle)?;
    let rest = &text[start..];
    let quote = rest.find('"')?;
    if !rest[..quote].trim().is_empty() {
        return None;
    }
    let parsed = parse_partial_json_string(text, start + quote + 1);
    Some(parsed.value)
}

fn partial_items(text: &str) -> Vec<String> {
    let Some(start) = find_array_start(text, "\"items\"") else {
        return Vec::new();
    };
    let mut items = Vec::new();
    let bytes = text.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch == ']' {
            return items;
        }
        if ch != '"' {
            i += 1;
            continue;
        }
        let parsed = parse_partial_json_string(text, i + 1);
        items.push(parsed.value);
        if parsed.closed {
            i = parsed.next_index + 1;
        } else {
            return items;
        }
    }
    items
}

fn partial_resume_count(text: &str) -> usize {
    let Some(start) = find_object_start(text, "\"resume_agent_ids\"") else {
        return 0;
    };
    let bytes = text.as_bytes();
    let mut count = 0usize;
    let mut expect_key = true;
    let mut i = start;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch == '}' {
            return count;
        }
        if ch == ',' {
            expect_key = true;
            i += 1;
            continue;
        }
        if ch != '"' {
            i += 1;
            continue;
        }
        let parsed = parse_partial_json_string(text, i + 1);
        if expect_key {
            if parsed.closed || !parsed.value.is_empty() {
                count += 1;
            }
            expect_key = false;
        }
        if !parsed.closed {
            return count;
        }
        i = parsed.next_index + 1;
    }
    count
}

fn key_followed_by(text: &str, needle: &str, expected: char) -> bool {
    text.find(needle).is_some_and(|index| {
        text[index + needle.len()..]
            .trim_start()
            .starts_with(expected)
    })
}

fn find_key_value(text: &str, needle: &str) -> Option<usize> {
    let index = text.find(needle)?;
    let rest = &text[index + needle.len()..];
    let colon = rest.find(':')?;
    if !rest[..colon].trim().is_empty() {
        return None;
    }
    Some(index + needle.len() + colon + 1)
}

fn find_array_start(text: &str, needle: &str) -> Option<usize> {
    let index = text.find(needle)?;
    let rest = &text[index + needle.len()..];
    let bracket = rest.find('[')?;
    if !rest[..bracket].trim().starts_with(':') && rest[..bracket].trim() != ":" {
        return None;
    }
    if !rest[..bracket]
        .trim()
        .chars()
        .all(|ch| ch == ':' || ch.is_whitespace())
    {
        return None;
    }
    Some(index + needle.len() + bracket + 1)
}

fn find_object_start(text: &str, needle: &str) -> Option<usize> {
    let index = text.find(needle)?;
    let rest = &text[index + needle.len()..];
    let brace = rest.find('{')?;
    if !rest[..brace]
        .trim()
        .chars()
        .all(|ch| ch == ':' || ch.is_whitespace())
    {
        return None;
    }
    Some(index + needle.len() + brace + 1)
}

struct PartialString {
    value: String,
    closed: bool,
    next_index: usize,
}

fn parse_partial_json_string(text: &str, start_index: usize) -> PartialString {
    let mut value = String::new();
    let tail = &text[start_index.min(text.len())..];
    let chars: Vec<(usize, char)> = tail.char_indices().collect();
    let mut i = 0usize;
    let byte_at = |index: usize| -> usize {
        chars
            .get(index)
            .map(|(offset, _)| start_index + *offset)
            .unwrap_or(text.len())
    };
    while i < chars.len() {
        let ch = chars[i].1;
        if ch == '"' {
            return PartialString {
                value,
                closed: true,
                next_index: byte_at(i),
            };
        }
        if ch != '\\' {
            value.push(ch);
            i += 1;
            continue;
        }
        let Some(&(_, escaped)) = chars.get(i + 1) else {
            return PartialString {
                value,
                closed: false,
                next_index: byte_at(i),
            };
        };
        i += 1;
        match escaped {
            'n' => value.push('\n'),
            't' => value.push('\t'),
            'r' => value.push('\r'),
            'b' => value.push('\u{0008}'),
            'f' => value.push('\u{000c}'),
            '"' | '\\' | '/' => value.push(escaped),
            'u' => {
                if i + 4 >= chars.len() {
                    return PartialString {
                        value,
                        closed: false,
                        next_index: byte_at(i),
                    };
                }
                let hex: String = chars[i + 1..i + 5].iter().map(|(_, ch)| *ch).collect();
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(decoded) => {
                        value.push(decoded);
                        i += 4;
                    }
                    None => {
                        return PartialString {
                            value,
                            closed: false,
                            next_index: byte_at(i),
                        };
                    }
                }
            }
            other => value.push(other),
        }
        i += 1;
    }
    PartialString {
        value,
        closed: false,
        next_index: text.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_partial_prompt_items_and_resume_map() {
        let partial = parse_streaming_args(
            r#"{"description":"Review files","prompt_template":"Review every","items":["src/a.ts","src/b"#,
        );
        assert_eq!(partial.description.as_deref(), Some("Review files"));
        assert_eq!(partial.prompt_template.as_deref(), Some("Review every"));
        assert_eq!(
            partial.items,
            vec!["src/a.ts".to_string(), "src/b".to_string()]
        );
        assert!(partial.items_started);

        let partial = parse_streaming_args(
            r#"{"description":"Resume reviews","resume_agent_ids":{"agent-old-1":"continue","agent-old-2":"cont"#,
        );
        assert_eq!(partial.resume_count, 2);
        assert!(partial.items_started);

        let partial = parse_streaming_args(r#"{"items":["src/a.ts","src/\"b.ts","src/c"#);
        assert_eq!(partial.items, vec!["src/a.ts", "src/\"b.ts", "src/c"]);
    }
}
