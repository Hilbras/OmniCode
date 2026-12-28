//! Live subagent card activity (streaming deltas, sub-tool calls/results,
//! active window content, latest activity).

use serde_json::Value;

use super::subagent_model::{StreamTone, SubagentCard, SubagentToolActivity, SubagentToolStatus};

impl SubagentCard {
    pub fn append_delta(&mut self, text: Option<&str>, thinking: Option<&str>) {
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            self.activity_text.push_str(text);
            cap_tail(&mut self.activity_text, 4000);
            self.stream_tone = StreamTone::Text;
        }
        if let Some(thinking) = thinking.filter(|text| !text.is_empty()) {
            self.thinking_text.push_str(thinking);
            cap_tail(&mut self.thinking_text, 4000);
            self.stream_tone = StreamTone::Thinking;
        }
    }

    pub fn record_tool_call(&mut self, call_id: &str, name: &str, args: &Value) {
        if let Some(existing) = self.tools.iter_mut().find(|tool| tool.id == call_id) {
            existing.name = name.to_string();
            existing.key_arg = extract_key_arg(name, args);
            existing.status = SubagentToolStatus::Running;
            existing.output.clear();
            return;
        }
        self.tools.push(SubagentToolActivity {
            id: call_id.to_string(),
            name: name.to_string(),
            key_arg: extract_key_arg(name, args),
            status: SubagentToolStatus::Running,
            output: String::new(),
        });
    }

    pub fn finish_tool_call(&mut self, call_id: &str, name: &str, output: &str, is_error: bool) {
        let status = if is_error {
            SubagentToolStatus::Failed
        } else {
            SubagentToolStatus::Done
        };
        let pos = self
            .tools
            .iter()
            .position(|tool| !call_id.is_empty() && tool.id == call_id)
            .or_else(|| self.tools.iter().rposition(|tool| tool.name == name));
        if let Some(pos) = pos
            && let Some(tool) = self.tools.get_mut(pos)
        {
            tool.status = status;
            tool.output.clear();
            tool.output.push_str(output);
            cap_tail(&mut tool.output, 4000);
        }
    }

    /// Old `getCurrentSubToolActivity`: latest running tool, else latest tool.
    pub fn current_tool(&self) -> Option<&SubagentToolActivity> {
        self.tools
            .iter()
            .rev()
            .find(|tool| tool.status == SubagentToolStatus::Running)
            .or_else(|| self.tools.last())
    }

    /// Old `computeLatestActivity`: latest tool `Using`/`Used`, else the last
    /// non-empty line of streamed text.
    pub fn latest_activity_line(&self) -> Option<String> {
        if let Some(tool) = self.current_tool() {
            let verb = if tool.status == SubagentToolStatus::Running {
                "Using"
            } else {
                "Used"
            };
            return Some(match tool.key_arg.as_deref() {
                Some(arg) if !arg.is_empty() => format!("{verb} {} ({arg})", tool.name),
                _ => format!("{verb} {}", tool.name),
            });
        }
        let text = if !self.activity_text.is_empty() {
            &self.activity_text
        } else {
            &self.thinking_text
        };
        last_non_empty_line(text)
    }

    /// Old `getActiveSubagentContent`: running tool output first, then the
    /// most recent streaming tone (text wins when text was streamed last).
    pub fn active_content(&self) -> Option<(String, StreamTone)> {
        if let Some(tool) = self
            .tools
            .iter()
            .rev()
            .find(|tool| tool.status == SubagentToolStatus::Running)
            && !tool.output.trim().is_empty()
        {
            return Some((tool.output.trim_end().to_string(), StreamTone::Text));
        }
        if self.stream_tone == StreamTone::Thinking && !self.thinking_text.trim().is_empty() {
            return Some((
                self.thinking_text.trim_end().to_string(),
                StreamTone::Thinking,
            ));
        }
        if !self.activity_text.trim().is_empty() {
            return Some((self.activity_text.trim_end().to_string(), StreamTone::Text));
        }
        if !self.thinking_text.trim().is_empty() {
            return Some((
                self.thinking_text.trim_end().to_string(),
                StreamTone::Thinking,
            ));
        }
        None
    }

    pub fn elapsed_seconds(&self, now_ms: u64) -> Option<u64> {
        let started = self.started_at_ms?;
        let end = self.ended_at_ms.unwrap_or(now_ms);
        Some(end.saturating_sub(started) / 1000)
    }

    pub fn finished_tool_count(&self) -> usize {
        self.tools
            .iter()
            .filter(|tool| tool.status != SubagentToolStatus::Running)
            .count()
    }
}

fn extract_key_arg(name: &str, args: &Value) -> Option<String> {
    let obj = args.as_object()?;
    let keys: &[&str] = match name {
        "Bash" => &["command"],
        "Read" | "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => &["file_path", "path"],
        "Grep" | "Glob" => &["pattern", "path"],
        "WebFetch" => &["url"],
        "WebSearch" => &["query"],
        "Agent" => &["description"],
        "Skill" => &["skill", "name"],
        _ => &[
            "file_path",
            "path",
            "command",
            "pattern",
            "url",
            "query",
            "description",
            "name",
        ],
    };
    for key in keys {
        let Some(value) = obj.get(*key).and_then(Value::as_str) else {
            continue;
        };
        let line = value.lines().next().unwrap_or("").trim();
        if !line.is_empty() {
            return Some(clip(&line.replace_whitespace_owned(), 70));
        }
    }
    None
}

trait ReplaceWhitespace {
    fn replace_whitespace_owned(&self) -> String;
}

impl ReplaceWhitespace for str {
    fn replace_whitespace_owned(&self) -> String {
        self.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn cap_tail(text: &mut String, max: usize) {
    let count = text.chars().count();
    if count > max {
        *text = text.chars().skip(count - max).collect();
    }
}

fn last_non_empty_line(text: &str) -> Option<String> {
    text.lines()
        .rev()
        .map(|line| line.trim())
        .find(|line| !line.is_empty())
        .map(str::to_string)
}
