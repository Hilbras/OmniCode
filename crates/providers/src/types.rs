//! Canonical provider-neutral message + tool types shared by every adapter.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Role in a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    /// Carries `Block::ToolResult` blocks.
    Tool,
    /// Chronological system-role content (e.g. frozen instruction updates).
    System,
}

/// One content block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Text {
        text: String,
    },
    Thinking {
        text: String,
        /// Provider signature / encrypted content for verbatim replay
        /// (Anthropic `signature`, Responses `encrypted_content`, Gemini
        /// `thoughtSignature`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
    },
    ToolCall {
        id: String,
        name: String,
        args: Value,
    },
    ToolResult {
        call_id: String,
        name: String,
        content: String,
        is_error: bool,
    },
    /// Opaque provider-native compaction item (OpenAI Responses/Codex seam),
    /// replayed verbatim on later turns.
    Compaction {
        id: String,
        encrypted_content: String,
    },
}

/// Where a message came from. Compaction needs this to tell a real user
/// prompt from an injected reminder or a compaction summary (old `PromptOrigin`
/// in `contextMemory/types.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MessageOrigin {
    /// A real user prompt (default).
    #[default]
    User,
    /// Injected context (system reminder, todo/goal reminder, continuation).
    Injection,
    /// The compaction summary message itself.
    CompactionSummary,
    /// The compaction recent-context message.
    CompactionRecentContext,
}

/// One message in canonical conversation history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub blocks: Vec<Block>,
    #[serde(default, skip_serializing_if = "is_default_origin")]
    pub origin: MessageOrigin,
}

fn is_default_origin(origin: &MessageOrigin) -> bool {
    *origin == MessageOrigin::User
}

impl Message {
    pub fn user(text: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            blocks: vec![Block::Text { text: text.into() }],
            origin: MessageOrigin::User,
        }
    }

    /// A user-role message injected by the harness (reminder / context), not a
    /// real user prompt.
    pub fn injected(text: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            blocks: vec![Block::Text { text: text.into() }],
            origin: MessageOrigin::Injection,
        }
    }

    /// A chronological system-role message (frozen instruction update notice).
    pub fn system(text: impl Into<String>) -> Self {
        Self {
            role: Role::System,
            blocks: vec![Block::Text { text: text.into() }],
            origin: MessageOrigin::Injection,
        }
    }

    pub fn with_origin(mut self, origin: MessageOrigin) -> Self {
        self.origin = origin;
        self
    }

    pub fn is_real_user(&self) -> bool {
        self.role == Role::User && self.origin == MessageOrigin::User
    }

    pub fn text(&self) -> String {
        self.blocks
            .iter()
            .filter_map(|b| match b {
                Block::Text { text } | Block::Thinking { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }
}

/// Tool/function definition exposed to the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// JSON Schema object for arguments.
    pub parameters: Value,
}

/// Return tool definitions in canonical (name-sorted) order so every request
/// body is byte-stable and keeps the provider cache prefix intact.
pub fn canonical_tool_specs(specs: &[ToolSpec]) -> Vec<ToolSpec> {
    let mut out = specs.to_vec();
    out.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.description.cmp(&b.description))
    });
    out
}

/// Constraint on tool use for one model request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolChoice {
    /// Let the provider choose (default when omitted).
    Auto,
    /// Keep tool definitions advertised but forbid invoking tools (final step).
    None,
}

/// What kind of wire protocol an endpoint speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Wire {
    /// OpenAI Chat Completions (`/chat/completions`).
    #[default]
    OpenAiChat,
    /// OpenAI Responses API (`/responses`).
    OpenAiResponses,
    /// Anthropic Messages (`/v1/messages`).
    Anthropic,
    /// Google GenAI (`:streamGenerateContent`).
    GoogleGenAi,
    /// Google Vertex AI Gemini publisher route.
    VertexAi,
}

/// Auth style for a provider endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum AuthStyle {
    #[default]
    Bearer,
    ApiKey,
    CustomHeader,
    None,
}

/// Token usage from one model call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
}

impl Usage {
    pub fn total(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }

    /// Prompt tokens across all input classes (uncached + cache read/write).
    /// Adapters report cached prompt tokens separately from `input_tokens` on
    /// Anthropic-style wires; OpenAI-style `prompt_tokens` already includes
    /// cached tokens, so this is the conservative provider-prompt sum used by
    /// the usage anchor.
    pub fn prompt_tokens(&self) -> u64 {
        self.input_tokens + self.cache_read_tokens + self.cache_write_tokens
    }

    /// Prompt + completion tokens (the context footprint after the response).
    pub fn context_tokens(&self) -> u64 {
        self.prompt_tokens() + self.output_tokens
    }
}

/// Why the model ended its turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    #[default]
    EndTurn,
    ToolUse,
    MaxTokens,
    StopSequence,
    /// Provider blocked the response (content filter / safety).
    ContentFilter,
    Other,
}

/// Streaming event emitted by an adapter while one model response is generated.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    TextDelta {
        text: String,
    },
    ThinkingDelta {
        text: String,
    },
    /// Opaque signature accompanying the preceding thinking text.
    ThinkingSignature {
        signature: String,
    },
    /// Provider-native compaction item (Responses/Codex seam).
    CompactionItem {
        id: String,
        encrypted_content: String,
    },
    /// Incremental tool-call argument fragment (live streaming UI only; a
    /// complete `ToolCall` is still emitted when the provider closes it).
    ToolCallDelta {
        id: String,
        name: Option<String>,
        arguments_part: String,
    },
    /// A complete tool call (assembled by the adapter across deltas).
    ToolCall {
        id: String,
        name: String,
        args: Value,
    },
    /// Final usage snapshot (may arrive once at the end).
    Usage(Usage),
    /// Final stop reason.
    Done {
        stop: StopReason,
    },
}

/// One model request in canonical form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelRequest {
    pub model: String,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Optional tool-choice constraint; `None` keeps the cached tool prefix
    /// advertised on the final step while forbidding more tool calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
}

/// Assembled model response (non-streaming convenience view).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelResponse {
    pub text: String,
    #[serde(default)]
    pub thinking: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_signature: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compaction_items: Vec<CompactionItemOut>,
    pub tool_calls: Vec<ToolCallOut>,
    pub usage: Usage,
    pub stop: StopReason,
}

/// One opaque provider-native compaction item captured from a response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompactionItemOut {
    pub id: String,
    pub encrypted_content: String,
}

/// One finalized tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallOut {
    pub id: String,
    pub name: String,
    pub args: Value,
}
