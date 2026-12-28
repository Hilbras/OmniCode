//! Small Markdown and chat-message renderer for the TUI transcript.

pub mod card;
pub mod highlight;
pub mod highlight_special;
pub mod highlight_specs;
pub mod highlight_theme;
pub mod inline;
pub mod inline_links;
pub mod inline_scanners;
pub mod messages;
pub mod parse;
pub mod parse_list;
pub mod parse_syntax;
pub mod question_card;
pub mod render;
pub mod render_blocks;
pub mod render_list;
pub mod render_quote;
pub mod style_text;
pub mod table;
#[cfg(test)]
mod tests;

pub use card::{ToolCard, ToolStatus, render_tool_card};
pub use inline::{Inline, parse_inline};
pub use messages::{render_assistant_message, render_user_message};
pub use parse::{Block, parse_blocks};
pub use render::{display_width, render_markdown, wrap_plain};
