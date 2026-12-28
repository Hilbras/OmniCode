//! OmniCode subagents (spec 0019): agent profiles, agent Markdown files,
//! scoped discovery, template rendering and the secondary-model pool.
//!
//! W1-01 (0019a) provides the profile/discovery/template/pool layer; the
//! runner and `Agent` tool are added by W1-02.

pub mod agent_file;
pub mod builtins;
pub mod depth;
pub mod discovery;
pub mod events;
pub mod history;
pub mod model;
pub mod pool;
pub mod profile;
pub mod registry;
mod registry_load;
mod registry_state;
mod registry_stop;
pub mod runner;
pub mod template;

pub use agent_file::{load_explicit_agent, parse_agent_file, parse_agent_text};
pub use builtins::{builtin_profile, builtin_profiles, default_subagents_filter};
pub use depth::{
    AgentRole, ChildCredential, CredentialPool, DELEGATE_BLOCKED_TOOLS,
    DELEGATE_LEAF_BLOCKED_TOOLS, blocked_for_role, role_for_depth,
};
pub use discovery::{AgentDiscovery, DiscoveryOptions, discover};
pub use model::{ChildModel, ChildModelContext};
pub use pool::{ModelBinding, ModelPool};
pub use profile::{
    AgentProfile, AgentSource, ToolFilter, default_name_from_path, validate_agent_name,
    wildcard_match,
};
pub use registry::{AgentRegistry, AgentStatus};
pub use runner::{SubagentRunner, SubagentSettings};
pub use template::{render_agent_body, render_agent_body_trimmed};
