//! Scheduled cron jobs and automations for the `/tasks` page (spec 0020d).

use std::path::Path;

use omnicode_sdk::cron::{AutomationStore, CronStore, format_schedule_time, is_stale};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleRow {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub detail: String,
    pub next: Option<String>,
    pub status: String,
    pub stale: bool,
}

fn preview(text: &str, max_bytes: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.len() <= max_bytes {
        return single;
    }
    let mut end = max_bytes;
    while end > 0 && !single.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &single[..end])
}

/// Load this session's durable cron jobs and the home's automations.
pub fn schedule_rows(home: &Path, session_id: Option<&str>, now_ms: i64) -> Vec<ScheduleRow> {
    let mut rows = Vec::new();
    if let Some(sid) = session_id {
        let store = CronStore::new(home, sid);
        if let Ok(file) = store.load() {
            for job in file.sorted_jobs() {
                rows.push(ScheduleRow {
                    id: job.id.clone(),
                    kind: "cron".to_string(),
                    label: format!("{} — {}", job.human_schedule(), preview(&job.prompt, 60)),
                    detail: format!("cron {}", job.schedule),
                    next: Some(format_schedule_time(
                        job.next_run_at,
                        job.timezone.as_deref(),
                    )),
                    status: if job.recurring {
                        "recurring".to_string()
                    } else {
                        "one-shot".to_string()
                    },
                    stale: is_stale(job.created_at, now_ms, false),
                });
            }
        }
    }
    if let Ok(automations) = AutomationStore::new(home).list() {
        for automation in automations {
            if let (Some(sid), Some(author)) = (session_id, automation.author_session_id.as_deref())
                && author != sid
            {
                continue;
            }
            rows.push(ScheduleRow {
                id: automation.id.clone(),
                kind: "automation".to_string(),
                label: automation.name.clone(),
                detail: format!(
                    "{} · {}",
                    automation.trigger_summary(),
                    automation.action_summary()
                ),
                next: automation
                    .next_due_at
                    .map(|ms| format_schedule_time(ms, automation.timezone.as_deref())),
                status: automation.status.as_str().to_string(),
                stale: false,
            });
        }
    }
    rows
}
