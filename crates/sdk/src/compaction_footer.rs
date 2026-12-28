//! Post-compaction recovery footer pieces (old `fullCompaction/{stateReminder,
//! contextRecovery, subagentSnapshot}.ts`): the durable state that survives a
//! summary imperfectly, rendered back bounded so it cannot recreate the bulk
//! compaction removed.

use omnicode_providers::MessageOrigin;

/// Old `POST_COMPACTION_STATE_HEADING`.
pub const POST_COMPACTION_STATE_HEADING: &str = "## State at Compaction";
/// Old `STATE_OBJECTIVE_MAX_CHARS`.
pub const STATE_OBJECTIVE_MAX_CHARS: usize = 160;
/// Old `STATE_SECTION_MAX_CHARS`.
pub const STATE_SECTION_MAX_CHARS: usize = 2_000;

/// Old `StateReminderGoal`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateReminderGoal {
    pub status: String,
    pub objective: String,
    pub turns_used: Option<u64>,
}

/// Old `StateReminderTodo` (status string: pending | in_progress | done).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateReminderTodo {
    pub status: String,
}

/// Old `StateReminderInput`.
#[derive(Debug, Clone, Default)]
pub struct StateReminderInput {
    pub goal: Option<StateReminderGoal>,
    pub todos: Vec<StateReminderTodo>,
    pub active_tasks: usize,
    pub max_section_chars: Option<usize>,
}

/// Old `renderStateReminder`.
pub fn render_state_reminder(input: &StateReminderInput) -> Option<String> {
    let max_section_chars = input
        .max_section_chars
        .filter(|v| *v >= 1)
        .unwrap_or(STATE_SECTION_MAX_CHARS);
    let mut lines: Vec<String> = Vec::new();
    if let Some(goal) = &input.goal {
        let turns_note = match goal.turns_used {
            Some(turns) if turns > 0 => format!(" — {turns} turn(s) used"),
            _ => String::new(),
        };
        lines.push(format!(
            "- Goal ({}): {}{}",
            goal.status,
            one_line(&goal.objective, STATE_OBJECTIVE_MAX_CHARS),
            turns_note
        ));
    }
    let (pending, in_progress, done) = todo_counts(&input.todos);
    let total = pending + in_progress + done;
    if total > 0 {
        lines.push(format!(
            "- Todos: {pending} pending, {in_progress} in progress, {done} done (the TODO List above is still current)"
        ));
    }
    if input.active_tasks > 0 {
        lines.push(format!(
            "- Background tasks: {} still running",
            input.active_tasks
        ));
    }
    if lines.is_empty() {
        return None;
    }
    let text = format!("{POST_COMPACTION_STATE_HEADING}\n{}", lines.join("\n"));
    if text.chars().count() <= max_section_chars {
        Some(text)
    } else {
        let clipped: String = text.chars().take(max_section_chars).collect();
        Some(format!("{clipped}\n(state reminder truncated)"))
    }
}

fn todo_counts(todos: &[StateReminderTodo]) -> (usize, usize, usize) {
    let mut pending = 0;
    let mut in_progress = 0;
    let mut done = 0;
    for todo in todos {
        match todo.status.as_str() {
            "pending" => pending += 1,
            "in_progress" => in_progress += 1,
            _ => done += 1,
        }
    }
    (pending, in_progress, done)
}

/// Old `oneLine`: collapse whitespace and clip so a value cannot forge a
/// markdown heading.
pub fn one_line(value: &str, max_chars: usize) -> String {
    let flat: String = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max_chars {
        flat
    } else {
        let clipped: String = flat.chars().take(max_chars).collect();
        format!("{clipped}…")
    }
}

/// Old `CONTEXT_RECOVERY_HEADING`.
pub const CONTEXT_RECOVERY_HEADING: &str = "## Context Recovery";

/// A wire log line range (old `WireLineRange`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WireLineRange {
    pub start: u64,
    pub end: u64,
}

/// Old `ContextRecoveryPointer`.
#[derive(Debug, Clone)]
pub struct ContextRecoveryPointer {
    pub journal_path: String,
    pub windows: Vec<WireLineRange>,
}

/// Old `context-recovery-footer.md` template.
pub const CONTEXT_RECOVERY_TEMPLATE: &str = "## Context Recovery
Everything before this note is still on disk in this agent's event log (read-only, append-only):
  {wire_path}
{window_lines}
If you need exact command output, file contents, error text, or the wording of an earlier request, look it up there instead of guessing. How to read it:
- Layout: one file per agent. agents/main/ is the main agent; each subagent has its own agents/<agentId>/wire.jsonl. A parent's log holds only the Agent tool call and the subagent's returned result — the subagent's own steps are in its own file.
- Format: one JSON record per line, append-only; `type` says what it is. The conversation is in `context.append_message` (user prompts) and `context.append_loop_event` (event.type: step.begin | content.part [text|think] | tool.call | tool.result | step.end). Every other type (llm.request, usage.record, token_counting.measured, metadata, profile.bind, …) is bookkeeping — skip it.
- Boundaries: `context.apply_compaction` marks a compaction (older lines stay in the file; grep for it to find exact boundaries). `context.undo` count=N retracts the previous N messages — treat retracted content as never having happened. `context.clear` resets the conversation.
- Externalized content: tool results over 50k chars may contain an `output_path` pointing to saved output; check the result's preservation notice before assuming the file contains everything. Read results are bounded by their own character budget and are not spilled again. Media parts are blob references, not inline.
- Reading: lines are long JSON (often 10k+ chars). Grep the file for a keyword to get line numbers, then Read exactly that line (line_offset=N, n_lines=1). Long records can span several Read results: follow Next Read with its column_offset until the line is complete, joining fragments without inserting newlines. To pull one field with real newlines when Bash is available: sed -n 'Np' wire.jsonl | jq -r '.event.result.output'. Prefer individual records over large ranges.";

/// Old `renderContextRecoveryPointer`.
pub fn render_context_recovery_pointer(pointer: &ContextRecoveryPointer) -> String {
    let summarized = pointer.windows.len().saturating_sub(1);
    let mut lines: Vec<String> = pointer
        .windows
        .iter()
        .enumerate()
        .map(|(index, range)| {
            let label = format!("window {}: lines {}–{}", index + 1, range.start, range.end);
            if index == summarized {
                format!("{label}   ← the conversation this note summarizes")
            } else {
                label
            }
        })
        .collect();
    let next_start = pointer.windows.last().map(|r| r.end + 1).unwrap_or(1);
    lines.push(format!(
        "window {} (the one you are in now) starts at line {next_start} with the `context.apply_compaction` record that carries this note — it is already in your context; no need to read it.",
        pointer.windows.len() + 1
    ));
    let window_lines = lines
        .iter()
        .map(|line| format!("  {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    CONTEXT_RECOVERY_TEMPLATE
        .replace("{wire_path}", &pointer.journal_path)
        .replace("{window_lines}", &window_lines)
        .trim_end()
        .to_string()
}

/// Old `POST_COMPACTION_SUBAGENTS_HEADING`.
pub const POST_COMPACTION_SUBAGENTS_HEADING: &str = "## Subagents Before Compaction";

/// Old `SubagentSnapshotEntry`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentSnapshotEntry {
    pub task_id: String,
    pub agent_id: Option<String>,
    pub description: String,
    pub subagent_type: Option<String>,
    pub status: String,
    /// Bounded result/error summary (agent_completed/agent_failed).
    pub summary: Option<String>,
}

/// Old `SubagentSnapshotConfig`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SubagentSnapshotConfig {
    pub max_entries: Option<usize>,
    pub max_description_chars: Option<usize>,
    pub max_total_chars: Option<usize>,
}

/// Old `renderSubagentSnapshot`.
pub fn render_subagent_snapshot(
    subagents: &[SubagentSnapshotEntry],
    config: &SubagentSnapshotConfig,
) -> Option<String> {
    let max_entries = config.max_entries.filter(|v| *v >= 1).unwrap_or(8);
    let max_description_chars = config
        .max_description_chars
        .filter(|v| *v >= 1)
        .unwrap_or(120);
    let max_total_chars = config.max_total_chars.filter(|v| *v >= 1).unwrap_or(4_000);
    let mut parts: Vec<String> = vec![POST_COMPACTION_SUBAGENTS_HEADING.to_string()];
    let mut used = POST_COMPACTION_SUBAGENTS_HEADING.chars().count();
    let mut written = 0usize;
    let mut resume_note = false;
    for subagent in subagents {
        let line = render_subagent_entry(subagent, max_description_chars);
        let entry_budget = line.chars().count() + 1;
        if written > 0 && used + entry_budget > max_total_chars {
            break;
        }
        if written >= max_entries {
            break;
        }
        used += line.chars().count();
        parts.push(line);
        written += 1;
        if subagent.agent_id.is_some() && subagent.status != "running" {
            resume_note = true;
        }
    }
    let not_listed = subagents.len().saturating_sub(written);
    if not_listed > 0 {
        parts.push(format!("({not_listed} more subagent(s) not listed)"));
    }
    if resume_note {
        parts.push("Subagents that are no longer running keep their own context; resume one with Agent(resume=\"<agent_id>\", ...) when its result is needed again.".to_string());
    }
    (written > 0).then(|| parts.join("\n"))
}

fn render_subagent_entry(subagent: &SubagentSnapshotEntry, max_description_chars: usize) -> String {
    let description = one_line(&subagent.description, max_description_chars);
    let type_part = match &subagent.subagent_type {
        Some(t) if !t.is_empty() => format!(" ({t})"),
        _ => String::new(),
    };
    let summary_part = match &subagent.summary {
        Some(summary) if !summary.trim().is_empty() => {
            format!(" — {}", one_line(summary, 120))
        }
        _ => String::new(),
    };
    format!(
        "- {} \"{}\"{} — {}{}",
        subagent.task_id, description, type_part, subagent.status, summary_part
    )
}

/// Origin helper kept here to avoid an unused import in the module graph.
#[allow(dead_code)]
fn _origin_default() -> MessageOrigin {
    MessageOrigin::User
}
