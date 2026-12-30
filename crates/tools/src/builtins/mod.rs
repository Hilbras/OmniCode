//! Builtin tools registered by default. Pure Rust, no network side effects except Bash,
//! which takes a structured `sh -c` path with timeout and output caps.

mod agent;
mod agent_batch;
mod agent_control;
mod agent_schema;
mod ask;
mod automation;
mod automation_control;
mod bash;
mod bash_support;
mod context;
mod cron;
mod cron_copy;
mod edit;
mod exit_plan_mode;
mod fetch_url;
mod glob_tool;
pub mod goal_helpers;
pub mod goal_tools;
mod grep_output;
mod grep_tool;
pub mod lsp;
pub mod media;
mod memory;
mod memory_copy;
mod memory_manage;
mod memory_write;
mod notebook;
mod notebook_doc;
mod notify;
mod patch;
mod permissions;
mod plan;
mod read;
mod read_encoding;
mod read_page;
mod read_status;
mod records;
mod records_source;
mod restore;
mod search_sessions;
mod search_util;
mod select;
mod skill_tool;
mod swarm;
mod swarm_args;
mod swarm_exec;
mod swarm_result;
mod tasks;
mod tasks_wait;
pub mod todo;
mod web_search;
mod worktree;
mod worktree_git;
mod write;

use std::sync::Arc;

use crate::registry::Registry;

/// Register the core builtin tools (without a skills catalog).
pub fn register_all(registry: &mut Registry) {
    read::register(registry);
    write::register(registry);
    edit::register(registry);
    patch::register(registry);
    glob_tool::register(registry);
    grep_tool::register(registry);
    media::register(registry);
    lsp::register(registry);
    search_sessions::register(registry);
    bash::register(registry);
    todo::register(registry);
    goal_tools::register(registry);
    ask::register(registry);
    select::register(registry);
    restore::register(registry);
    exit_plan_mode::register(registry);
    plan::register(registry);
    notify::register(registry);
    permissions::register(registry);
    notebook::register(registry);
    records::register(registry);
    worktree::register(registry);
    context::register(registry);
    agent::register(registry);
    swarm::register(registry);
    tasks::register(registry);
    cron::register(registry);
    automation::register(registry);
    automation_control::register(registry);
}

/// Register host-provided network tools only when the host supplies their
/// implementations (absent host => tools are not listed).
/// Register memory tools (`memory_search`, `memory_save`, `memory_forget`,
/// `memory_manage`, curated `memory`). Only called when memory is enabled so
/// a disabled feature exposes no tools or prompt surface.
pub fn register_memory(registry: &mut Registry) {
    memory::register(registry);
}

/// Build a registry with core builtins + memory tools (tests/hosts).
pub fn registry_with_memory() -> Registry {
    let mut r = Registry::new();
    register_all(&mut r);
    register_memory(&mut r);
    r
}

/// Register host-provided network tools only when the host supplies their
/// implementations (absent host => tools are not listed).
pub fn register_host_tools(registry: &mut Registry, web_search: bool, fetch_url: bool) {
    if web_search {
        web_search::register(registry);
    }
    if fetch_url {
        fetch_url::register(registry);
    }
}

pub use fetch_url::{html_to_text, validate_url};

/// Register builtins plus the `Skill` tool bound to a catalog.
pub fn register_with_skills(registry: &mut Registry, catalog: Arc<omnicode_skills::Catalog>) {
    register_all(registry);
    skill_tool::register(registry, catalog);
}

/// Build a registry containing the core builtins.
pub fn registry() -> Registry {
    let mut r = Registry::new();
    register_all(&mut r);
    r
}

/// Build a registry with builtins + skills.
pub fn registry_with_skills(catalog: Arc<omnicode_skills::Catalog>) -> Registry {
    let mut r = Registry::new();
    register_with_skills(&mut r, catalog);
    r
}
