//! Layer merge precedence: managed > project > global.

use crate::{Config, Layer};

/// Merge layers in precedence order for ordinary settings (as ordered by the
/// caller; managed > org > project > global). Policy statements always
/// assemble lowest to highest precedence: repo/project → user/global → org →
/// managed, preserving statement order within each layer and document.
pub fn merge(layers: &[(Layer, Config)]) -> Config {
    let mut out = Config::default();
    let mut project_policy = Vec::new();
    let mut global_policy = Vec::new();
    let mut org_policy = Vec::new();
    let mut managed_policy = Vec::new();
    for (layer, cfg) in layers {
        let statements = cfg.policy_statements();
        match layer {
            Layer::Project => project_policy.extend(statements),
            Layer::Global => global_policy.extend(statements),
            Layer::Org => org_policy.extend(statements),
            Layer::Managed => managed_policy.extend(statements),
        }
    }
    out.policy.statements = project_policy;
    out.policy.statements.extend(global_policy);
    out.policy.statements.extend(org_policy);
    out.policy.statements.extend(managed_policy);
    for (layer, cfg) in layers {
        match layer {
            Layer::Global | Layer::Project => {
                if !cfg.model.provider.is_empty() {
                    out.model.provider = cfg.model.provider.clone();
                }
                if !cfg.model.model.is_empty() {
                    out.model.model = cfg.model.model.clone();
                }
                if !cfg.model.effort.is_empty() {
                    out.model.effort = cfg.model.effort.clone();
                }
                out.permissions.mode = cfg.permissions.mode;
                if cfg.permissions.default_plan_mode {
                    out.permissions.default_plan_mode = true;
                }
                if !cfg.permissions.hard_deny.is_empty() {
                    out.permissions.hard_deny = cfg.permissions.hard_deny.clone();
                }
                if cfg.permissions.dangerous_command_guard.is_some() {
                    out.permissions.dangerous_command_guard =
                        cfg.permissions.dangerous_command_guard;
                }
                if cfg.permissions.exec_policy.is_some() {
                    out.permissions.exec_policy = cfg.permissions.exec_policy.clone();
                }
                out.sandbox = cfg.sandbox.clone();
                out.compaction = cfg.compaction.clone();
                out.auxiliary.merge_from(&cfg.auxiliary);
                out.loop_control = cfg.loop_control.clone();
                out.identity = cfg.identity.clone();
                out.providers = cfg.providers.clone();
                for (alias, entry) in &cfg.models {
                    out.models
                        .entry(alias.clone())
                        .or_default()
                        .merge_from(entry);
                }
                if !cfg.agents.extra_agent_dirs.is_empty() {
                    out.agents.extra_agent_dirs = cfg.agents.extra_agent_dirs.clone();
                }
                if cfg.secondary_model.default_model.is_some() {
                    out.secondary_model.default_model = cfg.secondary_model.default_model.clone();
                }
                for (alias, entry) in &cfg.secondary_model.models {
                    out.secondary_model
                        .models
                        .insert(alias.clone(), entry.clone());
                }
                let bg = &cfg.background;
                if bg.max_running_tasks.is_some() {
                    out.background.max_running_tasks = bg.max_running_tasks;
                }
                if bg.keep_alive_on_exit.is_some() {
                    out.background.keep_alive_on_exit = bg.keep_alive_on_exit;
                }
                if bg.bash_auto_background_on_timeout.is_some() {
                    out.background.bash_auto_background_on_timeout =
                        bg.bash_auto_background_on_timeout;
                }
                if bg.bash_task_timeout_s.is_some() {
                    out.background.bash_task_timeout_s = bg.bash_task_timeout_s;
                }
                if bg.print_background_mode.is_some() {
                    out.background.print_background_mode = bg.print_background_mode.clone();
                }
                if bg.print_wait_ceiling_s.is_some() {
                    out.background.print_wait_ceiling_s = bg.print_wait_ceiling_s;
                }
                if bg.print_max_turns.is_some() {
                    out.background.print_max_turns = bg.print_max_turns;
                }
                out.cron.merge_from(&cfg.cron);
                out.automation.merge_from(&cfg.automation);
                out.memory.merge_from(&cfg.memory);
                out.experimental.merge_from(&cfg.experimental);
                out.hooks.merge_from(&cfg.hooks);
                out.plugins.merge_from(&cfg.plugins);
                out.workspace.merge_from(&cfg.workspace);
                out.daemon.merge_from(&cfg.daemon);
                out.image.merge_from(&cfg.image);
                out.budgets.merge_from(&cfg.budgets);
                let sub = &cfg.subagent;
                if sub.timeout_ms.is_some() {
                    out.subagent.timeout_ms = sub.timeout_ms;
                }
                if sub.max_concurrent_children.is_some() {
                    out.subagent.max_concurrent_children = sub.max_concurrent_children;
                }
                if sub.max_spawn_depth.is_some() {
                    out.subagent.max_spawn_depth = sub.max_spawn_depth;
                }
                if sub.orchestrator_enabled.is_some() {
                    out.subagent.orchestrator_enabled = sub.orchestrator_enabled;
                }
                if sub.auto_resume.is_some() {
                    out.subagent.auto_resume = sub.auto_resume;
                }
                let swarm = &cfg.swarm;
                if swarm.timeout_ms.is_some() {
                    out.swarm.timeout_ms = swarm.timeout_ms;
                }
                if swarm.max_concurrency.is_some() {
                    out.swarm.max_concurrency = swarm.max_concurrency;
                }
            }
            // Organization documents contribute policy statements only.
            Layer::Org => {}
            Layer::Managed => {
                // Managed policy is unoverridable: take it wholesale.
                out.model = cfg.model.clone();
                out.permissions = cfg.permissions.clone();
                out.sandbox = cfg.sandbox.clone();
                out.compaction = cfg.compaction.clone();
                out.auxiliary = cfg.auxiliary.clone();
                out.loop_control = cfg.loop_control.clone();
                out.identity = cfg.identity.clone();
                out.providers = cfg.providers.clone();
                out.models = cfg.models.clone();
                out.agents = cfg.agents.clone();
                out.background = cfg.background.clone();
                out.cron = cfg.cron.clone();
                out.automation = cfg.automation.clone();
                out.memory = cfg.memory.clone();
                out.experimental = cfg.experimental.clone();
                out.secondary_model = cfg.secondary_model.clone();
                out.subagent = cfg.subagent.clone();
                out.swarm = cfg.swarm.clone();
                out.hooks = cfg.hooks.clone();
                out.plugins = cfg.plugins.clone();
                out.workspace = cfg.workspace.clone();
                out.daemon = cfg.daemon.clone();
                out.image = cfg.image.clone();
                out.budgets = cfg.budgets.clone();
            }
        }
    }
    out
}
