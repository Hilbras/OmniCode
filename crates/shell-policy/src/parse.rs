//! Bounded bash parsing: parse a source string with a node-count and
//! wall-clock budget, returning a flat list of `command` nodes (old
//! `BashParserService` + `PARSE_OPTIONS` in `dangerous-command-ask.ts`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tree_sitter::{Node, Parser};

use crate::grammar::LANGUAGE;

/// Parse options (old `PARSE_OPTIONS`).
#[derive(Debug, Clone, Copy)]
pub struct ParseOptions {
    pub timeout_ms: u64,
    pub max_nodes: usize,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            timeout_ms: 500,
            max_nodes: 10_000,
        }
    }
}

/// One `command` node snapshot: the node kind plus the source slice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCommand {
    pub kind: String,
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub name: Option<ParsedNode>,
    pub children: Vec<ParsedNode>,
}

/// A named/unnamed child of a `command` node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedNode {
    pub kind: String,
    pub named: bool,
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub children: Vec<ParsedNode>,
}

/// Outcome of parsing a source string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseResult {
    Ok {
        has_error: bool,
        commands: Vec<ParsedCommand>,
    },
    /// The node budget or timeout aborted the parse (old `aborted`).
    Aborted,
}

fn text_of<'a>(source: &'a str, node: &Node<'_>) -> &'a str {
    source.get(node.byte_range()).unwrap_or("")
}

fn snapshot(node: &Node<'_>, source: &str) -> ParsedNode {
    let mut children = Vec::new();
    let count = node.child_count();
    for i in 0..count {
        if let Some(child) = node.child(i) {
            children.push(snapshot(&child, source));
        }
    }
    ParsedNode {
        kind: node.kind().to_string(),
        named: node.is_named(),
        start: node.start_byte(),
        end: node.end_byte(),
        text: text_of(source, node).to_string(),
        children,
    }
}

fn collect_commands(
    node: &Node<'_>,
    source: &str,
    out: &mut Vec<ParsedCommand>,
    seen: &mut usize,
    max: usize,
) -> bool {
    *seen += 1;
    if *seen > max {
        return false;
    }
    if node.kind() == "command" {
        let mut name = None;
        let mut children = Vec::new();
        let count = node.child_count();
        for i in 0..count {
            if let Some(child) = node.child(i) {
                let snap = snapshot(&child, source);
                if child.kind() == "command_name" && name.is_none() {
                    name = Some(snap);
                } else {
                    children.push(snap);
                }
            }
        }
        out.push(ParsedCommand {
            kind: "command".into(),
            start: node.start_byte(),
            end: node.end_byte(),
            text: text_of(source, node).to_string(),
            name,
            children,
        });
    }
    let count = node.child_count();
    for i in 0..count {
        if let Some(child) = node.child(i)
            && !collect_commands(&child, source, out, seen, max)
        {
            return false;
        }
    }
    true
}

/// Parse a bash source string under the node/timeout budget.
pub fn parse_bash(source: &str, options: ParseOptions) -> ParseResult {
    let mut parser = Parser::new();
    let language: tree_sitter::Language = LANGUAGE.into();
    if parser.set_language(&language).is_err() {
        return ParseResult::Aborted;
    }
    let abort = Arc::new(AtomicBool::new(false));
    let started = Instant::now();
    let deadline = Duration::from_millis(options.timeout_ms);
    let abort_cb = abort.clone();
    let mut progress = move |_state: &tree_sitter::ParseState| {
        if started.elapsed() >= deadline {
            abort_cb.store(true, Ordering::SeqCst);
            std::ops::ControlFlow::Break(())
        } else {
            std::ops::ControlFlow::Continue(())
        }
    };
    let opts = tree_sitter::ParseOptions::new().progress_callback(&mut progress);
    let Some(tree) = parser.parse_with_options(
        &mut |i, _| {
            if i < source.len() {
                &source.as_bytes()[i..]
            } else {
                &[][..]
            }
        },
        None,
        Some(opts),
    ) else {
        return ParseResult::Aborted;
    };
    if abort.load(Ordering::SeqCst) {
        return ParseResult::Aborted;
    }
    let root = tree.root_node();
    let mut commands = Vec::new();
    let mut seen = 0usize;
    if !collect_commands(&root, source, &mut commands, &mut seen, options.max_nodes) {
        return ParseResult::Aborted;
    }
    ParseResult::Ok {
        has_error: root.has_error(),
        commands,
    }
}

/// Whether a source string parses cleanly (no error nodes) within budget.
pub fn is_simple_invocation(source: &str, options: ParseOptions) -> bool {
    match parse_bash(source, options) {
        ParseResult::Ok { has_error, .. } => !has_error,
        ParseResult::Aborted => false,
    }
}
