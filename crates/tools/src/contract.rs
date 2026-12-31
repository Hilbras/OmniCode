pub use crate::context::{AllowedHostsResolver, ToolContext};
pub use crate::lsp_port::{LspOperation, LspPort, LspRequest, LspResult};
pub use crate::schema::validate_against;

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolSource {
    #[default]
    Builtin,
    User,
    Mcp {
        server: String,
    },
    Plugin {
        id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Disclosure {
    Inline,
    Deferred,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SideEffect {
    None,
    Session,
    Workspace,
    External,
    All,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolMeta {
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub description: String,
    pub parameters: Value,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub destructive: bool,
    #[serde(default)]
    pub concurrent_safe: bool,
    #[serde(default)]
    pub source: ToolSource,
    #[serde(default = "default_side_effect")]
    pub side_effect: SideEffect,
    #[serde(default = "default_disclosure")]
    pub disclosure: Disclosure,
    pub max_output_bytes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    #[serde(default)]
    pub stop_turn_on_success: bool,
}

fn default_side_effect() -> SideEffect {
    SideEffect::None
}

fn default_disclosure() -> Disclosure {
    Disclosure::Inline
}

impl ToolMeta {
    /// A simple inline read-only/no-side-effect tool.
    pub fn new(name: &str, description: &str, parameters: Value) -> Self {
        Self {
            name: name.to_string(),
            aliases: Vec::new(),
            description: description.to_string(),
            parameters,
            read_only: false,
            destructive: false,
            concurrent_safe: false,
            source: ToolSource::Builtin,
            side_effect: SideEffect::None,
            disclosure: Disclosure::Inline,
            max_output_bytes: None,
            output_schema: None,
            stop_turn_on_success: false,
        }
    }

    /// Whether this tool can run concurrently with other non-conflicting calls.
    pub fn can_run_concurrently(&self) -> bool {
        self.concurrent_safe || self.read_only || self.side_effect == SideEffect::None
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolAccess {
    File {
        op: FileOp,
        path: String,
        recursive: bool,
    },
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileOp {
    Read,
    Write,
    ReadWrite,
    Search,
}

impl ToolAccess {
    pub fn read(path: impl Into<String>) -> Self {
        ToolAccess::File {
            op: FileOp::Read,
            path: path.into(),
            recursive: false,
        }
    }
    pub fn write(path: impl Into<String>) -> Self {
        ToolAccess::File {
            op: FileOp::Write,
            path: path.into(),
            recursive: false,
        }
    }
}

pub type ToolAccesses = Vec<ToolAccess>;
pub fn accesses_conflict(left: &ToolAccesses, right: &ToolAccesses) -> bool {
    left.iter()
        .any(|l| right.iter().any(|r| access_conflict(l, r)))
}

fn access_conflict(a: &ToolAccess, b: &ToolAccess) -> bool {
    match (a, b) {
        (ToolAccess::All, _) | (_, ToolAccess::All) => true,
        (
            ToolAccess::File {
                op: opa,
                path: pa,
                recursive: ra,
            },
            ToolAccess::File {
                op: opb,
                path: pb,
                recursive: rb,
            },
        ) => {
            let touches = opa != &FileOp::Read
                || opb != &FileOp::Read
                || opa == &FileOp::Search
                || opb == &FileOp::Search;
            if !touches {
                return false;
            }
            paths_overlap(Path::new(pa), *ra, Path::new(pb), *rb)
        }
    }
}

fn paths_overlap(a: &Path, ra: bool, b: &Path, rb: bool) -> bool {
    // Compare normalized spellings so `a`, `./a` and `dir/../a` serialize.
    let a = crate::path_policy::normalize_lexical(a);
    let b = crate::path_policy::normalize_lexical(b);
    let (a, b) = (a.as_path(), b.as_path());
    a == b || (ra && b.starts_with(a)) || (rb && a.starts_with(b))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolUpdate {
    pub kind: UpdateKind,
    pub text: String,
    pub percent: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateKind {
    Stdout,
    Stderr,
    Progress,
    Status,
}

pub type ToolUpdateCallback = Arc<dyn Fn(&str, ToolUpdate) + Send + Sync>;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spill {
    pub path: String,
    pub total_chars: usize,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolOutput {
    Text(String),
    Json(Value),
}

impl ToolOutput {
    pub fn text(&self) -> String {
        match self {
            ToolOutput::Text(t) => t.clone(),
            ToolOutput::Json(v) => v.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolResult {
    /// Canonical model-facing stored text.
    pub content: String,
    /// Schema-validated ephemeral machine value (CodeMode); never stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
    /// Compact bounded UI metadata (never a copy of content/output).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    #[serde(default)]
    pub is_error: bool,
    #[serde(default)]
    pub truncated: bool,
    /// True when this result was served from the turn's read-only dedupe cache.
    #[serde(default)]
    pub cached: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spill: Option<Spill>,
    #[serde(default)]
    pub stop_turn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl ToolResult {
    pub fn ok(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            output: None,
            metadata: None,
            is_error: false,
            truncated: false,
            cached: false,
            spill: None,
            stop_turn: false,
            note: None,
        }
    }

    pub fn err(content: impl Into<String>) -> Self {
        Self {
            is_error: true,
            ..Self::ok(content)
        }
    }

    pub fn with_output(mut self, output: Value) -> Self {
        self.output = Some(output);
        self
    }

    pub fn with_metadata(mut self, metadata: Value) -> Self {
        self.metadata = Some(metadata);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallRequest {
    pub call_id: String,
    pub name: String,
    pub args: Value,
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn meta(&self) -> &ToolMeta;

    /// Declare the resources this call touches (for scheduling + policy).
    fn accesses(&self, _args: &Value) -> ToolAccesses {
        Vec::new()
    }

    /// Validate args before execution; return a human-readable issue list.
    fn validate(&self, args: &Value) -> Vec<String> {
        crate::schema::validate_against(&self.meta().parameters, args)
    }

    /// Run the tool. Must not panic; return `ToolResult::err` on failure.
    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult;
}
