//! Prompt & context assembly (spec 0017): one deterministic, layered system
//! prompt from identity, workspace context, AGENTS.md, skills/plugin sections,
//! and an optional `$OMNICODE_HOME/SYSTEM.md` override.

pub mod agents_md;
pub mod assemble;
pub mod behavior;
pub mod coding;
pub mod context_management;
pub mod environment;
pub mod identity;
pub mod model;
pub mod reminders;
pub mod style;
pub mod system_md;
pub mod templates;
pub mod tools_guide;

pub use assemble::assemble;
pub use model::{PromptInput, SystemPrompt};
pub use templates::Vars;
