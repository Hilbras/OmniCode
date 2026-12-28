//! Deterministic Markdown block parser for the TUI transcript.
//!
//! Mirrors what the old TUI's marked setup produced for the constructs it
//! rendered: ATX/setext headings, paragraphs, fenced/indented code, grouped
//! nested bullet/ordered lists (with tasks and loose spacing), multi-block
//! list items, block-level blockquotes (nested, lazy continuation), horizontal
//! rules and GFM tables, plus `Space` tokens for blank-line runs (so block
//! spacing matches the old renderer's token adjacency rules).

use super::parse_syntax::{
    fence_open, heading, is_blockquote, is_rule, is_table_row, is_table_sep, list_marker,
    setext_level, starts_block, table_cells,
};

/// One parsed block.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// A blank-line run (old marked `space` token): renders one blank line.
    Space,
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    Code {
        lang: String,
        lines: Vec<String>,
    },
    List(List),
    Quote(Vec<Block>),
    Rule,
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
        raw: String,
    },
}

/// A list group.
#[derive(Debug, Clone, PartialEq)]
pub struct List {
    pub ordered: bool,
    pub start: u64,
    pub loose: bool,
    pub items: Vec<ListItem>,
}

/// One list item; its body is a sequence of blocks (paragraphs, nested lists,
/// code, quotes, …).
#[derive(Debug, Clone, PartialEq)]
pub struct ListItem {
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
}

/// Parse Markdown into blocks. Never panics; malformed input becomes paragraphs.
pub fn parse_blocks(input: &str) -> Vec<Block> {
    let normalized = input.replace('\t', "   ");
    let lines: Vec<String> = normalized.lines().map(str::to_string).collect();
    let mut parser = Parser { lines };
    parser.blocks(0)
}

pub(super) struct Parser {
    pub(super) lines: Vec<String>,
}

impl Parser {
    /// Parse blocks from `idx` to the end of `self.lines`.
    pub(super) fn blocks(&mut self, mut idx: usize) -> Vec<Block> {
        let mut out = Vec::new();
        while idx < self.lines.len() {
            let line = self.lines[idx].clone();
            let trimmed = line.trim_end();
            if trimmed.trim().is_empty() {
                out.push(Block::Space);
                while idx < self.lines.len() && self.lines[idx].trim().is_empty() {
                    idx += 1;
                }
                continue;
            }
            if let Some(fence) = fence_open(trimmed) {
                let (block, next) = self.code_block(idx, &fence);
                out.push(block);
                idx = next;
                continue;
            }
            if let Some((level, text)) = heading(trimmed) {
                out.push(Block::Heading { level, text });
                idx += 1;
                continue;
            }
            if is_rule(trimmed) {
                out.push(Block::Rule);
                idx += 1;
                continue;
            }
            if is_blockquote(trimmed) {
                let (blocks, next) = self.quote_block(idx);
                out.push(Block::Quote(blocks));
                idx = next;
                continue;
            }
            if super::parse_syntax::indent_of(&line) >= 4 {
                let (block, next) = self.indented_code(idx);
                out.push(block);
                idx = next;
                continue;
            }
            if list_marker(&line).is_some() {
                let (list, next) = self.list_block(idx);
                out.push(Block::List(list));
                idx = next;
                continue;
            }
            if is_table_row(trimmed)
                && idx + 1 < self.lines.len()
                && is_table_sep(&self.lines[idx + 1])
            {
                let (block, next) = self.table_block(idx);
                out.push(block);
                idx = next;
                continue;
            }
            if idx + 1 < self.lines.len()
                && let Some(level) = setext_level(&self.lines[idx + 1])
                && super::parse_syntax::indent_of(&self.lines[idx + 1]) <= 3
            {
                out.push(Block::Heading {
                    level,
                    text: trimmed.trim().to_string(),
                });
                idx += 2;
                continue;
            }
            let (para, next) = self.paragraph(idx);
            out.push(Block::Paragraph(para));
            idx = next;
        }
        out
    }

    fn paragraph(&self, start: usize) -> (String, usize) {
        let mut para: Vec<String> = Vec::new();
        let mut i = start;
        while i < self.lines.len() {
            let cur = self.lines[i].trim_end();
            if cur.trim().is_empty() {
                break;
            }
            if !para.is_empty()
                && (starts_block(&self.lines, i)
                    || (i + 1 < self.lines.len() && setext_level(&self.lines[i + 1]).is_some()))
            {
                break;
            }
            para.push(cur.to_string());
            i += 1;
        }
        (para.join("\n"), i)
    }

    fn code_block(&self, start: usize, fence: &str) -> (Block, usize) {
        let line = self.lines[start].trim_start();
        let lang = line
            .trim_start_matches('`')
            .trim_start_matches('~')
            .trim()
            .to_string();
        let mut code: Vec<String> = Vec::new();
        let mut i = start + 1;
        let mut closed = false;
        while i < self.lines.len() {
            let cur = self.lines[i].trim_end();
            if is_closing_fence(cur, fence) {
                closed = true;
                i += 1;
                break;
            }
            code.push(cur.to_string());
            i += 1;
        }
        // Streaming partial closing fence (old `trimPartialClosingFences`).
        if !closed && let Some(last) = code.last() {
            let first = fence.chars().next().unwrap_or('`');
            if !last.is_empty() && last.len() < fence.len() && last.chars().all(|c| c == first) {
                code.pop();
            }
        }
        (Block::Code { lang, lines: code }, i)
    }

    fn indented_code(&self, start: usize) -> (Block, usize) {
        let mut code = Vec::new();
        let mut i = start;
        while i < self.lines.len() {
            let line = self.lines[i].trim_end();
            if line.trim().is_empty() {
                code.push(String::new());
                i += 1;
                continue;
            }
            if super::parse_syntax::indent_of(line) < 4 {
                break;
            }
            code.push(line[4..].to_string());
            i += 1;
        }
        while code.last().is_some_and(|l| l.is_empty()) {
            code.pop();
        }
        (
            Block::Code {
                lang: String::new(),
                lines: code,
            },
            i,
        )
    }

    fn quote_block(&mut self, start: usize) -> (Vec<Block>, usize) {
        let mut lines: Vec<String> = Vec::new();
        let mut i = start;
        while i < self.lines.len() {
            let line = self.lines[i].clone();
            let trimmed = line.trim_start();
            if let Some(rest) = trimmed.strip_prefix('>') {
                lines.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
                i += 1;
                continue;
            }
            if !line.trim().is_empty()
                && !starts_block(&self.lines, i)
                && lines.last().is_some_and(|l| !l.trim().is_empty())
            {
                lines.push(line.trim_start().to_string());
                i += 1;
                continue;
            }
            break;
        }
        let mut sub = Parser { lines };
        (sub.blocks(0), i)
    }

    fn table_block(&self, start: usize) -> (Block, usize) {
        let headers = table_cells(&self.lines[start]);
        let mut rows = Vec::new();
        let mut raw_lines = vec![self.lines[start].clone(), self.lines[start + 1].clone()];
        let mut i = start + 2;
        // GFM tables absorb following non-blank lines until a block starter;
        // a line without pipes becomes a single-cell row (old marked).
        while i < self.lines.len() {
            let cur = self.lines[i].trim_end();
            if cur.trim().is_empty() || starts_block(&self.lines, i) {
                break;
            }
            rows.push(table_cells(cur));
            raw_lines.push(self.lines[i].clone());
            i += 1;
        }
        (
            Block::Table {
                headers,
                rows,
                raw: raw_lines.join("\n"),
            },
            i,
        )
    }
}

pub(super) fn is_closing_fence(line: &str, fence: &str) -> bool {
    let t = line.trim();
    let ch = fence.chars().next().unwrap_or('`');
    let count = t.chars().take_while(|c| *c == ch).count();
    count >= fence.len() && t[count..].trim().is_empty()
}
