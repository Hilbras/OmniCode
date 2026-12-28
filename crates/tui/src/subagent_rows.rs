//! Discovered subagent profiles for the `/subagents` page and startup binding.

use std::path::Path;

use omnicode_config::Config;
use omnicode_sdk::subagent::{DiscoveryOptions, discover};

use crate::state::SubagentRow;

pub fn subagent_rows(home: &Path, work_dir: &Path, config: &Config) -> Vec<SubagentRow> {
    let mut options = DiscoveryOptions::new(work_dir, home);
    options.extra_dirs = config.agents.resolved_dirs(home);
    options.plugin_dirs = omnicode_sdk::plugins_runtime::agent_dirs(home, config);
    match discover(&options) {
        Ok(found) => found
            .profiles
            .values()
            .map(|profile| SubagentRow {
                name: profile.name.clone(),
                description: profile.description.clone(),
                scope: profile.source.label(),
                when_to_use: profile.when_to_use.clone(),
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}
