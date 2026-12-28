//! Lightweight code syntax highlighting mirroring the old TUI's cli-highlight
//! theme: keywords blue, built-ins cyan, numbers/comments green, function
//! declaration names yellow, classes blue, XML/HTML tags grey, attributes
//! cyan, diff additions/deletions in the palette's diff colours. Strings stay
//! plain (old `codeHighlightTheme` reset string/regexp to plain).

use ratatui::style::Style;

use crate::markdown::highlight_special;
use crate::markdown::highlight_specs::spec_for;
pub use crate::markdown::highlight_theme::{Lang, TokenKind, token_style};
use crate::markdown::style_text::{StyledText, push_run};
use crate::theme::Palette;

/// Highlight `code` (split into lines) for `lang`.
pub fn highlight_code(code: &str, lang: &str, palette: &Palette) -> Vec<Vec<StyledText>> {
    let parsed = Lang::from_name(lang);
    match parsed {
        Lang::Plain => return plain_lines(code, palette),
        Lang::Json => return highlight_special::json(code, palette),
        Lang::Diff => return highlight_special::diff(code, palette),
        Lang::Html => return highlight_special::html(code, palette),
        Lang::Yaml => return highlight_special::yaml(code, palette),
        _ => {}
    }
    let spec = spec_for(parsed);
    let base = token_style(TokenKind::Plain, palette);
    let mut in_block = false;
    let mut lines = Vec::new();
    for line in split_code_lines(code) {
        let chars: Vec<char> = line.chars().collect();
        let mut out: Vec<StyledText> = Vec::new();
        let mut i = 0usize;
        let mut pending_decl: Option<TokenKind> = None;
        while i < chars.len() {
            let ch = chars[i];
            if in_block {
                let rest: String = chars[i..].iter().collect();
                if let Some(close) = rest.find("*/") {
                    let end = i + rest[..close].chars().count() + 2;
                    let text: String = chars[i..end].iter().collect();
                    push_run(&mut out, &text, token_style(TokenKind::Comment, palette));
                    i = end;
                    in_block = false;
                } else {
                    let text: String = chars[i..].iter().collect();
                    push_run(&mut out, &text, token_style(TokenKind::Comment, palette));
                    i = chars.len();
                }
                continue;
            }
            if spec.block_comment && ch == '/' && chars.get(i + 1) == Some(&'*') {
                let rest: String = chars[i..].iter().collect();
                if let Some(close) = rest.find("*/") {
                    let end = i + rest[..close].chars().count() + 2;
                    let text: String = chars[i..end].iter().collect();
                    push_run(&mut out, &text, token_style(TokenKind::Comment, palette));
                    i = end;
                } else {
                    push_run(&mut out, &rest, token_style(TokenKind::Comment, palette));
                    in_block = true;
                    i = chars.len();
                }
                continue;
            }
            if spec.slash_comment && ch == '/' && chars.get(i + 1) == Some(&'/') {
                let text: String = chars[i..].iter().collect();
                push_run(&mut out, &text, token_style(TokenKind::Comment, palette));
                break;
            }
            if spec.dash_comment && ch == '-' && chars.get(i + 1) == Some(&'-') {
                let text: String = chars[i..].iter().collect();
                push_run(&mut out, &text, token_style(TokenKind::Comment, palette));
                break;
            }
            if spec.hash_comment && ch == '#' && (i == 0 || chars[i - 1].is_whitespace()) {
                let text: String = chars[i..].iter().collect();
                push_run(&mut out, &text, token_style(TokenKind::Comment, palette));
                break;
            }
            if ch == '"' || ch == '\'' || ch == '`' {
                // Strings: old theme resets string tokens to plain.
                let (text, next) = scan_string(&chars, i);
                push_run(&mut out, &text, token_style(TokenKind::String, palette));
                pending_decl = None;
                i = next;
                continue;
            }
            if ch.is_ascii_digit()
                || (ch == '.' && chars.get(i + 1).is_some_and(|c| c.is_ascii_digit()))
            {
                let mut j = i;
                while j < chars.len()
                    && (chars[j].is_ascii_alphanumeric() || chars[j] == '.' || chars[j] == '_')
                {
                    j += 1;
                }
                let text: String = chars[i..j].iter().collect();
                push_run(&mut out, &text, token_style(TokenKind::Number, palette));
                pending_decl = None;
                i = j;
                continue;
            }
            if ch.is_alphabetic() || ch == '_' {
                let mut j = i;
                while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_') {
                    j += 1;
                }
                let word: String = chars[i..j].iter().collect();
                let key = if spec.case_insensitive {
                    word.to_ascii_lowercase()
                } else {
                    word.clone()
                };
                let kind = if spec.keywords.contains(&key.as_str()) {
                    let lower = word.to_ascii_lowercase();
                    if matches!(lower.as_str(), "fn" | "func" | "function" | "def") {
                        pending_decl = Some(TokenKind::Function);
                    } else if matches!(
                        lower.as_str(),
                        "class" | "struct" | "enum" | "trait" | "interface"
                    ) {
                        pending_decl = Some(TokenKind::Class);
                    } else if pending_decl.is_none() {
                        // Keep a pending decl through intermediate keywords
                        // (e.g. `pub fn`, `export function`), otherwise clear.
                    }
                    TokenKind::Keyword
                } else if let Some(decl) = pending_decl.take() {
                    decl
                } else if spec.builtins.contains(&key.as_str()) {
                    if key == key.to_ascii_uppercase() && key.len() > 1 {
                        TokenKind::Keyword
                    } else {
                        TokenKind::Builtin
                    }
                } else {
                    TokenKind::Plain
                };
                push_run(&mut out, &word, token_style(kind, palette));
                i = j;
                continue;
            }
            // Plain punctuation/whitespace runs.
            let mut j = i;
            while j < chars.len() {
                let c = chars[j];
                if c == '"'
                    || c == '\''
                    || c == '`'
                    || c.is_ascii_digit()
                    || c.is_alphabetic()
                    || c == '_'
                {
                    break;
                }
                if (spec.slash_comment && c == '/' && chars.get(j + 1) == Some(&'/'))
                    || (spec.block_comment && c == '/' && chars.get(j + 1) == Some(&'*'))
                    || (spec.dash_comment && c == '-' && chars.get(j + 1) == Some(&'-'))
                    || (spec.hash_comment && c == '#' && (j == 0 || chars[j - 1].is_whitespace()))
                {
                    break;
                }
                j += 1;
            }
            if j == i {
                j = i + 1;
            }
            let text: String = chars[i..j].iter().collect();
            push_run(&mut out, &text, base);
            i = j;
        }
        lines.push(out);
    }
    lines
}

/// Split code text into lines like the old renderer (`text.split("\n")`).
pub fn split_code_lines(code: &str) -> Vec<String> {
    let mut lines: Vec<String> = code.split('\n').map(str::to_string).collect();
    // Old marked code token text has no trailing newline; a trailing empty
    // line comes from an explicit blank at the end of a fence — keep one
    // trailing element only when the source had content after the last \n.
    if lines.len() > 1 && lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines
}

fn scan_string(chars: &[char], start: usize) -> (String, usize) {
    let quote = chars[start];
    let mut out = String::new();
    out.push(quote);
    let mut i = start + 1;
    while i < chars.len() {
        let c = chars[i];
        out.push(c);
        if c == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        i += 1;
        if c == quote {
            break;
        }
    }
    (out, i)
}

pub fn plain_lines(code: &str, palette: &Palette) -> Vec<Vec<StyledText>> {
    let style = Style::default().fg(palette.text);
    split_code_lines(code)
        .into_iter()
        .map(|line| {
            if line.is_empty() {
                Vec::new()
            } else {
                vec![StyledText::new(line, style)]
            }
        })
        .collect()
}
