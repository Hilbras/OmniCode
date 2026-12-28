//! Synthetic completion notifications for terminal background tasks (spec 0020b).

use std::io::{Read, Seek, SeekFrom};

use omnicode_tools::task_port::TaskSnapshot;

pub const NOTIFICATION_PREVIEW_BYTES: usize = 4096;

/// Newest output preview for a terminal task (log file tail, falling back to
/// captured stdout/stderr).
pub fn task_output_preview(snapshot: &TaskSnapshot, max_bytes: usize) -> Option<String> {
    if let Some(path) = &snapshot.output_path
        && let Ok(mut file) = std::fs::File::open(path)
        && let Ok(metadata) = file.metadata()
    {
        let len = metadata.len();
        if len > 0 {
            let start = len.saturating_sub(max_bytes as u64);
            if file.seek(SeekFrom::Start(start)).is_ok() {
                let mut bytes = vec![0u8; max_bytes.min(len as usize)];
                if let Ok(n) = file.read(&mut bytes) {
                    bytes.truncate(n);
                    let text = String::from_utf8_lossy(&bytes).to_string();
                    let text = if start > 0 {
                        match text.find('\n') {
                            Some(index) if index + 1 < text.len() => text[index + 1..].to_string(),
                            _ => text,
                        }
                    } else {
                        text
                    };
                    let trimmed = text.trim_end();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_string());
                    }
                }
            }
        }
    }
    let mut combined = String::new();
    if !snapshot.stdout.is_empty() {
        combined.push_str(&snapshot.stdout);
    }
    if !snapshot.stderr.is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&snapshot.stderr);
    }
    let trimmed = combined.trim_end();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.len() > max_bytes {
        let mut start = trimmed.len() - max_bytes;
        while start < trimmed.len() && !trimmed.is_char_boundary(start) {
            start += 1;
        }
        Some(trimmed[start..].to_string())
    } else {
        Some(trimmed.to_string())
    }
}

/// Build the synthetic user message delivered for a terminal task.
pub fn build_task_notification(snapshot: &TaskSnapshot) -> String {
    let severity = if matches!(
        snapshot.status,
        omnicode_tools::TaskStatus::Failed | omnicode_tools::TaskStatus::TimedOut
    ) {
        "warning"
    } else {
        "info"
    };
    let mut lines = vec![
        format!(
            "<notification id=\"task-{}-{}\" category=\"task\" type=\"task_completed\" source_kind=\"background_task\" source_id=\"{}\">",
            snapshot.task_id,
            snapshot.status.as_str(),
            snapshot.task_id
        ),
        format!("Title: Background task {}", snapshot.status.as_str()),
        format!("Severity: {severity}"),
        format!("task_id: {}", snapshot.task_id),
        format!("status: {}", snapshot.status.as_str()),
    ];
    if let Some(code) = snapshot.exit_code {
        lines.push(format!("exit_code: {code}"));
    }
    if !snapshot.description.is_empty() {
        lines.push(format!("description: {}", snapshot.description));
    }
    if let Some(path) = &snapshot.output_path {
        lines.push(format!("output_path: {path}"));
    }
    if let Some(preview) = task_output_preview(snapshot, NOTIFICATION_PREVIEW_BYTES) {
        lines.push("[output]".into());
        lines.push(preview);
    } else {
        lines.push("[output]".into());
        lines.push("[no output available]".into());
    }
    lines.push("</notification>".into());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use omnicode_tools::task_port::{TaskKind, TaskStatus};

    fn snap(status: TaskStatus) -> TaskSnapshot {
        TaskSnapshot {
            task_id: "task-7".into(),
            description: "build project".into(),
            pid: 1,
            status,
            exit_code: Some(0),
            stdout: "hello from task".into(),
            stderr: String::new(),
            kind: TaskKind::Process,
            started_at: 0,
            ended_at: Some(10),
            output_path: None,
            command: Some("echo hi".into()),
            owner_turn: Some(1),
            detached: true,
        }
    }

    #[test]
    fn notification_contains_task_fields_and_preview() {
        let text = build_task_notification(&snap(TaskStatus::Completed));
        assert!(
            text.contains("<notification id=\"task-task-7-completed\""),
            "{text}"
        );
        assert!(text.contains("task_id: task-7"));
        assert!(text.contains("status: completed"));
        assert!(!text.contains("output_path")); // no path set on snapshot
        assert!(text.contains("hello from task"));
        let failed = build_task_notification(&snap(TaskStatus::Failed));
        assert!(failed.contains("Severity: warning"));
    }

    #[test]
    fn preview_reads_log_tail() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("task-7.log");
        std::fs::write(&log, "old\nLAST LINE\n").unwrap();
        let mut snapshot = snap(TaskStatus::Completed);
        snapshot.stdout.clear();
        snapshot.output_path = Some(log.display().to_string());
        let text = build_task_notification(&snapshot);
        assert!(text.contains("output_path: "), "{text}");
        assert!(text.contains("LAST LINE"), "{text}");
    }
}
