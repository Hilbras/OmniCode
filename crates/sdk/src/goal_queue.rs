//! Goal queue storage (old `goal-queue-store.ts`): upcoming goals persisted at
//! `<home>/sessions/<id>/upcoming-goals.json` and promoted after a goal
//! completes.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::errors::{ErrorCategory, SdkError, SdkResult};

pub const GOAL_QUEUE_FILE: &str = "upcoming-goals.json";
pub const MAX_GOAL_OBJECTIVE_LENGTH: usize = 4000;

/// One upcoming goal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingGoal {
    pub id: String,
    pub objective: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct GoalQueueFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    goals: Vec<UpcomingGoal>,
}

fn queue_error(message: impl Into<String>) -> SdkError {
    SdkError::new("config_invalid", ErrorCategory::Config, message)
}

/// Path of the session's upcoming-goals file.
pub fn queue_path(home: &Path, session_id: &str) -> PathBuf {
    home.join("sessions").join(session_id).join(GOAL_QUEUE_FILE)
}

fn normalize_objective(objective: &str) -> SdkResult<String> {
    let objective = objective.trim();
    if objective.is_empty() {
        return Err(queue_error("Goal objective cannot be empty"));
    }
    if objective.chars().count() > MAX_GOAL_OBJECTIVE_LENGTH {
        return Err(queue_error(format!(
            "Goal objective cannot exceed {MAX_GOAL_OBJECTIVE_LENGTH} characters. Put long content in a file and reference the file path."
        )));
    }
    Ok(objective.to_string())
}

/// Read the queue (missing/invalid file → empty queue, like the old store).
pub fn read_queue(home: &Path, session_id: &str) -> SdkResult<Vec<UpcomingGoal>> {
    let path = queue_path(home, session_id);
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Ok(Vec::new());
    };
    let Ok(parsed) = serde_json::from_str::<GoalQueueFile>(&raw) else {
        return Ok(Vec::new());
    };
    Ok(parsed.goals)
}

fn write_queue(home: &Path, session_id: &str, goals: &[UpcomingGoal]) -> SdkResult<()> {
    let path = queue_path(home, session_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| queue_error(e.to_string()))?;
    }
    let doc = json!({ "version": 1, "goals": goals });
    std::fs::write(
        path,
        serde_json::to_vec_pretty(&doc).map_err(|e| queue_error(e.to_string()))?,
    )
    .map_err(|e| queue_error(e.to_string()))
}

fn next_goal_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let ms = omnicode_kernel::now_ms() as u64;
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    format!("q-{ms:x}-{n}")
}

fn timestamp() -> String {
    omnicode_kernel::now_ms().to_string()
}

/// Append an upcoming goal to the end of the queue.
pub fn append_queue_item(
    home: &Path,
    session_id: &str,
    objective: &str,
) -> SdkResult<Vec<UpcomingGoal>> {
    let objective = normalize_objective(objective)?;
    let mut goals = read_queue(home, session_id)?;
    let now = timestamp();
    goals.push(UpcomingGoal {
        id: next_goal_id(),
        objective,
        created_at: now.clone(),
        updated_at: now,
    });
    write_queue(home, session_id, &goals)?;
    Ok(goals)
}

/// Remove an upcoming goal by id.
pub fn remove_queue_item(
    home: &Path,
    session_id: &str,
    goal_id: &str,
) -> SdkResult<Vec<UpcomingGoal>> {
    let mut goals = read_queue(home, session_id)?;
    goals.retain(|g| g.id != goal_id);
    write_queue(home, session_id, &goals)?;
    Ok(goals)
}

/// Move an upcoming goal up or down in the queue.
pub fn move_queue_item(
    home: &Path,
    session_id: &str,
    goal_id: &str,
    up: bool,
) -> SdkResult<Vec<UpcomingGoal>> {
    let mut goals = read_queue(home, session_id)?;
    if let Some(index) = goals.iter().position(|g| g.id == goal_id) {
        let target = if up {
            index.checked_sub(1)
        } else if index + 1 < goals.len() {
            Some(index + 1)
        } else {
            None
        };
        if let Some(target) = target {
            goals.swap(index, target);
            write_queue(home, session_id, &goals)?;
        }
    }
    Ok(goals)
}

/// Update one upcoming goal's objective in place (old goal-queue edit dialog).
pub fn update_queue_item(
    home: &Path,
    session_id: &str,
    goal_id: &str,
    objective: &str,
) -> SdkResult<Vec<UpcomingGoal>> {
    let objective = normalize_objective(objective)?;
    let mut goals = read_queue(home, session_id)?;
    if let Some(goal) = goals.iter_mut().find(|g| g.id == goal_id) {
        goal.objective = objective;
        goal.updated_at = timestamp();
        write_queue(home, session_id, &goals)?;
    }
    Ok(goals)
}

/// Remove and return the first upcoming goal (promoted when the current goal
/// completes).
pub fn pop_queue_front(home: &Path, session_id: &str) -> SdkResult<Option<UpcomingGoal>> {
    let mut goals = read_queue(home, session_id)?;
    if goals.is_empty() {
        return Ok(None);
    }
    let first = goals.remove(0);
    write_queue(home, session_id, &goals)?;
    Ok(Some(first))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_read_move_remove_and_pop() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        append_queue_item(home, "s-1", "First").unwrap();
        append_queue_item(home, "s-1", "Second").unwrap();
        let goals = read_queue(home, "s-1").unwrap();
        assert_eq!(goals.len(), 2);
        assert_eq!(goals[0].objective, "First");
        // Edit the first objective in place.
        let updated = update_queue_item(home, "s-1", &goals[0].id, "First edited").unwrap();
        assert_eq!(updated[0].objective, "First edited");
        assert_eq!(
            read_queue(home, "s-1").unwrap()[0].objective,
            "First edited"
        );
        // Move second up.
        let moved = move_queue_item(home, "s-1", &goals[1].id, true).unwrap();
        assert_eq!(moved[0].objective, "Second");
        assert_eq!(moved[1].objective, "First edited");
        // Remove first.
        let remaining = remove_queue_item(home, "s-1", &goals[0].id).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].objective, "Second");
        // Pop front empties the queue.
        let popped = pop_queue_front(home, "s-1").unwrap().unwrap();
        assert_eq!(popped.objective, "Second");
        assert!(read_queue(home, "s-1").unwrap().is_empty());
        // Missing session dir → empty queue, empty objective rejected.
        assert!(read_queue(home, "missing").unwrap().is_empty());
        assert!(append_queue_item(home, "s-1", "   ").is_err());
        assert!(append_queue_item(home, "s-1", &"x".repeat(4001)).is_err());
    }
}
