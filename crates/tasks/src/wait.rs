//! Wait-outcome classification shared by print-mode loops and tests (spec 0020b).

use omnicode_tools::task_port::TaskSnapshot;

use crate::registry::TaskManager;
use omnicode_tools::task_port::TaskPort;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitOutcome {
    NoTasks,
    NotFound(String),
    Completed(Vec<TaskSnapshot>),
    TimedOut(Vec<TaskSnapshot>),
}

/// Classify raw `wait_for` results relative to the requested task id.
pub fn classify(results: Vec<TaskSnapshot>, task_id: Option<&str>) -> WaitOutcome {
    if let Some(id) = task_id {
        let Some(snapshot) = results.into_iter().find(|s| s.task_id == id) else {
            return WaitOutcome::NotFound(id.to_string());
        };
        if snapshot.status.is_terminal() {
            return WaitOutcome::Completed(vec![snapshot]);
        }
        return WaitOutcome::TimedOut(vec![snapshot]);
    }
    if results.is_empty() {
        return WaitOutcome::NoTasks;
    }
    let terminal: Vec<TaskSnapshot> = results
        .iter()
        .filter(|s| s.status.is_terminal())
        .cloned()
        .collect();
    if !terminal.is_empty() {
        WaitOutcome::Completed(terminal)
    } else {
        WaitOutcome::TimedOut(results)
    }
}

/// Wait on the manager for a specific task or any running task, classified.
pub fn wait_for_tasks(
    manager: &TaskManager,
    timeout_ms: u64,
    task_id: Option<&str>,
) -> WaitOutcome {
    if let Some(id) = task_id
        && manager.snapshot(id).is_none()
    {
        return WaitOutcome::NotFound(id.to_string());
    }
    if task_id.is_none()
        && manager
            .list()
            .iter()
            .all(|snapshot| snapshot.status.is_terminal())
    {
        return WaitOutcome::NoTasks;
    }
    let results = manager.wait_for(timeout_ms, task_id);
    classify(results, task_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use omnicode_tools::task_port::{TaskKind, TaskStatus};

    fn snap(id: &str, status: TaskStatus) -> TaskSnapshot {
        TaskSnapshot {
            task_id: id.into(),
            description: String::new(),
            pid: 0,
            status,
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            kind: TaskKind::Process,
            started_at: 0,
            ended_at: None,
            output_path: None,
            command: None,
            owner_turn: None,
            detached: true,
        }
    }

    #[test]
    fn classifies_completed_timed_out_not_found_and_empty() {
        assert_eq!(classify(vec![], None), WaitOutcome::NoTasks);
        assert_eq!(
            classify(vec![snap("a", TaskStatus::Running)], None),
            WaitOutcome::TimedOut(vec![snap("a", TaskStatus::Running)])
        );
        assert_eq!(
            classify(
                vec![
                    snap("a", TaskStatus::Running),
                    snap("b", TaskStatus::Completed)
                ],
                None
            ),
            WaitOutcome::Completed(vec![snap("b", TaskStatus::Completed)])
        );
        assert_eq!(
            classify(vec![snap("a", TaskStatus::Stopped)], Some("a")),
            WaitOutcome::Completed(vec![snap("a", TaskStatus::Stopped)])
        );
        assert_eq!(
            classify(vec![], Some("missing")),
            WaitOutcome::NotFound("missing".into())
        );
    }
}
