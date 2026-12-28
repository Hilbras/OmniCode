//! Highlight language families, token kinds and keywords tables mirroring
//! the old TUI's cli-highlight default theme.

use ratatui::style::{Color, Style};

use crate::theme::Palette;

/// Language family for the generic tokenizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Rust,
    Js,
    Python,
    Bash,
    Go,
    Sql,
    C,
    Json,
    Diff,
    Html,
    Yaml,
    Plain,
}

impl Lang {
    pub fn from_name(lang: &str) -> Self {
        let lower = lang.trim().to_ascii_lowercase();
        let first = lower.split_whitespace().next().unwrap_or("");
        match first {
            "rust" | "rs" => Lang::Rust,
            "ts" | "typescript" | "tsx" | "js" | "javascript" | "jsx" | "mjs" | "cjs" => Lang::Js,
            "python" | "py" => Lang::Python,
            "bash" | "sh" | "shell" | "zsh" | "console" => Lang::Bash,
            "go" | "golang" => Lang::Go,
            "sql" => Lang::Sql,
            "c" | "cpp" | "c++" | "cc" | "h" | "hpp" | "java" | "cs" | "csharp" | "css"
            | "scss" | "swift" | "kotlin" | "kt" | "php" | "ruby" | "rb" => Lang::C,
            "json" | "jsonc" => Lang::Json,
            "diff" | "patch" => Lang::Diff,
            "html" | "xml" | "svg" | "xhtml" | "vue" => Lang::Html,
            "yaml" | "yml" => Lang::Yaml,
            _ => Lang::Plain,
        }
    }
}

/// Style for a semantic token kind.
pub fn token_style(kind: TokenKind, palette: &Palette) -> Style {
    match kind {
        TokenKind::Plain | TokenKind::String => Style::default().fg(palette.text),
        TokenKind::Keyword | TokenKind::Class => Style::default().fg(Color::Blue),
        TokenKind::Builtin | TokenKind::Type | TokenKind::Attr => Style::default().fg(Color::Cyan),
        TokenKind::Number | TokenKind::Comment => Style::default().fg(Color::Green),
        TokenKind::Meta | TokenKind::Tag => Style::default().fg(Color::DarkGray),
        TokenKind::Function => Style::default().fg(Color::Yellow),
        TokenKind::DiffAdd => Style::default().fg(palette.success),
        TokenKind::DiffDel => Style::default().fg(palette.error),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Plain,
    Keyword,
    Builtin,
    Type,
    Number,
    String,
    Comment,
    Meta,
    Function,
    Class,
    Tag,
    Attr,
    DiffAdd,
    DiffDel,
}
