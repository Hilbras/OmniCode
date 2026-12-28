//! Plan-mode helpers: write guard, tool facts, and reminder text.

use std::path::{Path, PathBuf};

use omnicode_providers::ToolCallOut;
use omnicode_tools::contract::{FileOp, ToolAccess};
use omnicode_tools::registry::Registry;
use serde_json::{Value, json};

use crate::AgentConfig;

/// Whether a tool call must be blocked in plan mode: it writes workspace
/// files and at least one target is not the current plan file.
pub fn blocks_plan_write(registry: &Registry, call: &ToolCallOut, config: &AgentConfig) -> bool {
    let Some(entry) = registry.resolve(&call.name) else {
        return false;
    };
    let writes: Vec<String> = entry
        .tool
        .accesses(&call.args)
        .into_iter()
        .filter_map(|access| match access {
            ToolAccess::File {
                op: FileOp::Write | FileOp::ReadWrite,
                path,
                ..
            } => Some(path),
            _ => None,
        })
        .collect();
    if writes.is_empty() {
        return false;
    }
    let plan_file = config
        .plan_file
        .as_ref()
        .map(|p| resolve_path(&config.cwd, p));
    writes
        .iter()
        .any(|path| Some(resolve_path(&config.cwd, Path::new(path))) != plan_file)
}

fn resolve_path(cwd: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

/// Tools that are always blocked while plan mode is active (task/cron
/// mutations added in later waves; the check is wired now).
pub fn blocks_plan_tool(name: &str) -> bool {
    matches!(
        name,
        "TaskStop"
            | "CronCreate"
            | "CronDelete"
            | "AutomationCreate"
            | "AutomationPause"
            | "AutomationResume"
            | "AutomationDelete"
    )
}

/// Structured facts handed to tools via [`omnicode_tools::ToolContext::facts`].
pub fn plan_facts(config: &AgentConfig) -> std::collections::BTreeMap<String, Value> {
    let mut facts = std::collections::BTreeMap::new();
    facts.insert("plan_mode".to_string(), json!(config.plan_mode));
    if let Some(plan_file) = &config.plan_file {
        facts.insert(
            "plan_file".to_string(),
            json!(plan_file.display().to_string()),
        );
    }
    facts
}

/// Denial message for a blocked plan-mode write (old `planModeWriteDeniedMessage`).
pub fn write_denied_message(config: &AgentConfig) -> String {
    let plan_path = config.plan_file.as_ref().map(|p| p.display().to_string());
    format!(
        "Plan mode is active. You may only write to the current plan file: {}. \
         Call ExitPlanMode to exit plan mode before editing other files.",
        plan_path
            .as_deref()
            .unwrap_or("(no plan file selected yet)")
    )
}
