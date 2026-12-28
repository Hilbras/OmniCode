//! OmniCode skills — progressive SKILL.md catalog shared by CLI, daemon, SDK.
//!
//! ```text
//! discover(roots, cwd) -> Catalog { list(), get(name), prompt_block(budget), activate(name, args) }
//! ```
//!
//! A skill is a directory with `SKILL.md` (YAML frontmatter + body) inside a root.
//! Sources carry a trust label; project/plugin/community bodies are wrapped as
//! untrusted when activated. Same-priority name clashes with different content
//! are refused (ambiguous) rather than silently shadowed.

pub mod catalog;
pub mod discovery;
pub mod lock;
pub mod parser;
pub mod roots;
pub mod scan;
pub mod types;

pub use catalog::{ActivateError, Activation, Catalog};
pub use discovery::{Discovered, discover};
pub use lock::LockFile;
pub use parser::{parse_skill, parse_skill_dir};
pub use roots::{SkillRoot, default_roots, project_roots, roots_for, user_roots};
pub use scan::{Finding, scan};
pub use types::{Skill, SkillFrontmatter, SkillSource, Trust, normalize_name};

/// Skills error type.
#[derive(Debug, thiserror::Error)]
pub enum SkillError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("missing frontmatter in {0}")]
    FrontmatterMissing(String),
    #[error("invalid frontmatter in {0}: {1}")]
    FrontmatterInvalid(String, String),
    #[error("skill name mismatch in {path}: frontmatter {found:?} != directory {expected:?}")]
    NameMismatch {
        path: String,
        found: String,
        expected: String,
    },
    #[error("description too long in {path}: {len} > {max}")]
    DescriptionTooLong {
        path: String,
        len: usize,
        max: usize,
    },
    #[error("body too large in {path}: {len} > {max} bytes")]
    BodyTooLarge {
        path: String,
        len: usize,
        max: usize,
    },
    #[error("unsupported skill type {0:?}")]
    UnsupportedType(String),
    #[error("skill not found: {0}")]
    NotFound(String),
    #[error("ambiguous skill {name:?}: {paths:?}")]
    Ambiguous { name: String, paths: Vec<String> },
}

pub type Result<T> = std::result::Result<T, SkillError>;

/// Hard caps shared by parser and discovery (from the cross-project study).
pub const MAX_DESCRIPTION_LEN: usize = 1024;
pub const MAX_SKILL_BYTES: usize = 100_000;
