//! `WorktreeList` / `WorktreeCreate` / `WorktreeRemove` — git worktree
//! operations using argument-array git invocations (no shell; spec 0021e).

use std::path::Path;

use async_trait::async_trait;
use serde_json::{Value, json};

use super::worktree_git::{
    Entry, git_failure, parse_porcelain, repo_root, run_git, same_path, validate_branch,
    validate_ref,
};
use crate::contract::{
    SideEffect, Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult,
};
use crate::registry::Registry;

pub struct WorktreeListTool {
    meta: ToolMeta,
}

pub struct WorktreeCreateTool {
    meta: ToolMeta,
}

pub struct WorktreeRemoveTool {
    meta: ToolMeta,
}

impl WorktreeListTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "WorktreeList",
            "List git worktrees for the current repository using argument-array git invocation. No shell is used.",
            json!({"type": "object", "properties": {}}),
        );
        meta.aliases = vec!["worktree_list".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        Self { meta }
    }
}

impl WorktreeCreateTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "WorktreeCreate",
            "Create a git worktree at a path inside the current repository. Requires branch and path; never uses --force.",
            json!({
                "type": "object",
                "properties": {
                    "branch": {"type": "string", "description": "New branch name. Must be a valid git branch name."},
                    "path": {"type": "string", "description": "Worktree directory. Must be inside the repository."},
                    "base": {"type": "string", "description": "Optional base revision; defaults to HEAD."}
                },
                "required": ["branch", "path"]
            }),
        );
        meta.aliases = vec!["worktree_create".into()];
        meta.side_effect = SideEffect::External;
        meta.destructive = true;
        Self { meta }
    }
}

impl WorktreeRemoveTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "WorktreeRemove",
            "Remove a registered git worktree. Refuses dirty worktrees and never uses --force.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Registered worktree path. Dirty worktrees are refused."}
                },
                "required": ["path"]
            }),
        );
        meta.aliases = vec!["worktree_remove".into()];
        meta.side_effect = SideEffect::External;
        meta.destructive = true;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(WorktreeListTool::new()));
    registry.register(std::sync::Arc::new(WorktreeCreateTool::new()));
    registry.register(std::sync::Arc::new(WorktreeRemoveTool::new()));
}

#[async_trait]
impl Tool for WorktreeListTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, _args: &Value) -> ToolAccesses {
        vec![ToolAccess::File {
            op: crate::contract::FileOp::Search,
            path: ".".into(),
            recursive: true,
        }]
    }

    async fn execute(&self, _args: Value, ctx: &ToolContext) -> ToolResult {
        let root = match repo_root(&ctx.cwd) {
            Ok(root) => root,
            Err(e) => return ToolResult::err(e),
        };
        let (code, stdout, stderr) = match run_git(&root, &["worktree", "list", "--porcelain"]) {
            Ok(out) => out,
            Err(e) => return ToolResult::err(e),
        };
        if code != 0 {
            return ToolResult::err(git_failure(&stderr, "git worktree list failed."));
        }
        let entries: Vec<Value> = parse_porcelain(&stdout)
            .iter()
            .map(Entry::to_json)
            .collect();
        let output = serde_json::to_string_pretty(&json!({
            "repository": root.display().to_string(),
            "worktrees": entries,
        }))
        .unwrap_or_default();
        ToolResult::ok(output)
    }
}

#[async_trait]
impl Tool for WorktreeCreateTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, args: &Value) -> ToolAccesses {
        args.get("path")
            .and_then(|v| v.as_str())
            .map(|p| vec![ToolAccess::write(p)])
            .unwrap_or_default()
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(branch) = args.get("branch").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'branch'");
        };
        let Some(raw_path) = args.get("path").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'path'");
        };
        if let Err(e) = validate_branch(branch) {
            return ToolResult::err(e);
        }
        let base = args.get("base").and_then(|v| v.as_str()).map(str::trim);
        if let Some(base) = base {
            if base.is_empty() {
                return ToolResult::err("Base revision must not be empty.");
            }
            if let Err(e) = validate_ref(base) {
                return ToolResult::err(e);
            }
        }
        let target = match ctx.guard_path(raw_path) {
            Ok(path) => path,
            Err(e) => return ToolResult::err(e),
        };
        let root = match repo_root(&ctx.cwd) {
            Ok(root) => root,
            Err(e) => return ToolResult::err(e),
        };
        if !target.starts_with(&root) || target == root {
            return ToolResult::err(format!(
                "Worktree path must be inside repository {}: {}",
                root.display(),
                target.display()
            ));
        }
        if target.exists() {
            return ToolResult::err(format!(
                "Worktree path already exists: {}",
                target.display()
            ));
        }
        let target_text = target.to_string_lossy().to_string();
        let mut git_args: Vec<&str> = vec!["worktree", "add", "-b", branch, &target_text];
        if let Some(base) = base {
            git_args.push(base);
        }
        let (code, stdout, stderr) = match run_git(&root, &git_args) {
            Ok(out) => out,
            Err(e) => return ToolResult::err(e),
        };
        if code != 0 {
            return ToolResult::err(git_failure(&stderr, "git worktree add failed."));
        }
        let mut output = format!("Created worktree {target_text} on branch {branch}.");
        let extra = stdout.trim();
        if !extra.is_empty() {
            output.push('\n');
            output.push_str(extra);
        }
        let mut result = ToolResult::ok(output);
        result.metadata = Some(json!({"worktree": target_text, "branch": branch}));
        result
    }
}

#[async_trait]
impl Tool for WorktreeRemoveTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, args: &Value) -> ToolAccesses {
        args.get("path")
            .and_then(|v| v.as_str())
            .map(|p| vec![ToolAccess::write(p)])
            .unwrap_or_default()
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(raw_path) = args.get("path").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'path'");
        };
        let target = match ctx.guard_path(raw_path) {
            Ok(path) => path,
            Err(e) => return ToolResult::err(e),
        };
        let root = match repo_root(&ctx.cwd) {
            Ok(root) => root,
            Err(e) => return ToolResult::err(e),
        };
        let (code, stdout, stderr) = match run_git(&root, &["worktree", "list", "--porcelain"]) {
            Ok(out) => out,
            Err(e) => return ToolResult::err(e),
        };
        if code != 0 {
            return ToolResult::err(git_failure(&stderr, "git worktree list failed."));
        }
        let entries = parse_porcelain(&stdout);
        if entries
            .first()
            .is_some_and(|entry| same_path(Path::new(&entry.path), &target))
        {
            return ToolResult::err("Refusing to remove the main worktree.");
        }
        let Some(entry) = entries
            .iter()
            .find(|entry| same_path(Path::new(&entry.path), &target))
        else {
            return ToolResult::err(format!("Not a registered worktree: {}", target.display()));
        };
        let entry_path = entry.path.clone();
        let (code, stdout, stderr) = match run_git(
            Path::new(&entry_path),
            &["status", "--porcelain", "--untracked-files=normal"],
        ) {
            Ok(out) => out,
            Err(e) => return ToolResult::err(e),
        };
        if code != 0 {
            return ToolResult::err(git_failure(&stderr, "Could not check worktree status."));
        }
        if !stdout.trim().is_empty() {
            return ToolResult::err(format!(
                "Refusing to remove dirty worktree {entry_path}. Commit or clean changes first."
            ));
        }
        let (code, _stdout, stderr) = match run_git(&root, &["worktree", "remove", &entry_path]) {
            Ok(out) => out,
            Err(e) => return ToolResult::err(e),
        };
        if code != 0 {
            return ToolResult::err(git_failure(&stderr, "git worktree remove failed."));
        }
        ToolResult::ok(format!("Removed worktree {entry_path}."))
    }
}
