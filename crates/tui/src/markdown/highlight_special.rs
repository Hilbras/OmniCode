//! Specialised highlighters for JSON, diff, HTML/XML and YAML fences.

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use crate::markdown::highlight::split_code_lines;
use crate::markdown::style_text::StyledText;
use crate::theme::Palette;

fn style(color: Color) -> Style {
    Style::default().fg(color)
}

/// JSON: keys cyan, numbers green, keyword literals blue, strings plain.
pub fn json(code: &str, palette: &Palette) -> Vec<Vec<StyledText>> {
    let mut lines = Vec::new();
    for line in split_code_lines(code) {
        let chars: Vec<char> = line.chars().collect();
        let mut out: Vec<StyledText> = Vec::new();
        let mut i = 0usize;
        while i < chars.len() {
            let c = chars[i];
            if c == '"' {
                let end = scan_quote(&chars, i);
                let text: String = chars[i..end].iter().collect();
                // A string followed by `:` (ignoring spaces) is a key.
                let mut k = end;
                while k < chars.len() && chars[k] == ' ' {
                    k += 1;
                }
                let is_key = chars.get(k) == Some(&':');
                let color = if is_key { Color::Cyan } else { palette.text };
                out.push(StyledText::new(text, style(color)));
                i = end;
                continue;
            }
            if c.is_ascii_digit()
                || (c == '-' && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit()))
            {
                let mut j = i + 1;
                while j < chars.len()
                    && (chars[j].is_ascii_digit()
                        || chars[j] == '.'
                        || chars[j] == 'e'
                        || chars[j] == 'E'
                        || chars[j] == '+'
                        || chars[j] == '-')
                {
                    j += 1;
                }
                out.push(StyledText::new(
                    chars[i..j].iter().collect::<String>(),
                    style(Color::Green),
                ));
                i = j;
                continue;
            }
            if c.is_alphabetic() {
                let mut j = i;
                while j < chars.len() && chars[j].is_alphanumeric() {
                    j += 1;
                }
                let word: String = chars[i..j].iter().collect();
                let color = if matches!(word.as_str(), "true" | "false" | "null") {
                    Color::Blue
                } else {
                    palette.text
                };
                out.push(StyledText::new(word, style(color)));
                i = j;
                continue;
            }
            let mut j = i + 1;
            while j < chars.len()
                && !chars[j].is_ascii_digit()
                && !chars[j].is_alphabetic()
                && chars[j] != '"'
            {
                j += 1;
            }
            out.push(StyledText::new(
                chars[i..j].iter().collect::<String>(),
                style(palette.text),
            ));
            i = j;
        }
        lines.push(out);
    }
    lines
}

fn scan_quote(chars: &[char], start: usize) -> usize {
    let mut i = start + 1;
    while i < chars.len() {
        if chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i] == '"' {
            return i + 1;
        }
        i += 1;
    }
    chars.len()
}

/// Unified diff: `+` lines success, `-` lines error, hunk headers plain.
pub fn diff(code: &str, palette: &Palette) -> Vec<Vec<StyledText>> {
    split_code_lines(code)
        .into_iter()
        .map(|line| {
            let text = line.clone();
            let color = if text.starts_with('+') && !text.starts_with("+++") {
                palette.success
            } else if text.starts_with('-') && !text.starts_with("---") {
                palette.error
            } else {
                palette.text
            };
            if text.is_empty() {
                Vec::new()
            } else {
                vec![StyledText::new(text, style(color))]
            }
        })
        .collect()
}

/// HTML/XML: tags grey, tag names blue, attribute names cyan, strings plain.
pub fn html(code: &str, palette: &Palette) -> Vec<Vec<StyledText>> {
    let mut lines = Vec::new();
    for line in split_code_lines(code) {
        let chars: Vec<char> = line.chars().collect();
        let mut out = Vec::new();
        let mut i = 0usize;
        while i < chars.len() {
            if chars[i] != '<' {
                let mut j = i;
                while j < chars.len() && chars[j] != '<' {
                    j += 1;
                }
                out.push(StyledText::new(
                    chars[i..j].iter().collect::<String>(),
                    style(palette.text),
                ));
                i = j;
                continue;
            }
            // Parse `<...>` up to the closing `>` outside quotes.
            let mut j = i + 1;
            let mut in_quote: Option<char> = None;
            while j < chars.len() {
                let c = chars[j];
                if let Some(q) = in_quote {
                    if c == q {
                        in_quote = None;
                    }
                } else if c == '"' || c == '\'' {
                    in_quote = Some(c);
                } else if c == '>' {
                    break;
                }
                j += 1;
            }
            let end = (j + 1).min(chars.len());
            let tag: String = chars[i..end].iter().collect();
            highlight_tag(&tag, palette, &mut out);
            i = end;
        }
        lines.push(out);
    }
    lines
}

fn highlight_tag(tag: &str, palette: &Palette, out: &mut Vec<StyledText>) {
    let grey = style(Color::DarkGray);
    let chars: Vec<char> = tag.chars().collect();
    let mut i = 0usize;
    let push = |out: &mut Vec<StyledText>, text: &str, s: Style| {
        if !text.is_empty() {
            out.push(StyledText::new(text, s));
        }
    };
    // Opening bracket (and lookup for redundant closure).
    push(out, "<", grey);
    i += 1;
    let mut is_name = true;
    let mut in_quote: Option<char> = None;
    let mut current = String::new();
    let flush = |out: &mut Vec<StyledText>, current: &mut String, is_name: &bool| {
        if current.is_empty() {
            return;
        }
        let s = if *is_name {
            style(Color::Blue)
        } else {
            style(Color::Cyan)
        };
        out.push(StyledText::new(std::mem::take(current), s));
    };
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = in_quote {
            current.push(c);
            if c == q {
                push(out, &current, style(palette.text));
                current.clear();
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            flush(out, &mut current, &is_name);
            in_quote = Some(c);
            current.push(c);
            i += 1;
            continue;
        }
        if c == ' ' {
            flush(out, &mut current, &is_name);
            push(out, " ", grey);
            is_name = false;
            i += 1;
            continue;
        }
        if c == '=' {
            flush(out, &mut current, &is_name);
            push(out, "=", grey);
            i += 1;
            continue;
        }
        if c == '>' || c == '/' {
            flush(out, &mut current, &is_name);
            push(out, &c.to_string(), grey);
            i += 1;
            continue;
        }
        current.push(c);
        i += 1;
    }
    if !current.is_empty() {
        flush(out, &mut current, &is_name);
    }
}

/// YAML: keys cyan, values plain, comments green.
pub fn yaml(code: &str, palette: &Palette) -> Vec<Vec<StyledText>> {
    split_code_lines(code)
        .into_iter()
        .map(|line| {
            if line.is_empty() {
                return Vec::new();
            }
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') {
                return vec![StyledText::new(line, style(Color::Green))];
            }
            if let Some(colon) = line.find(':') {
                let key = &line[..colon];
                let rest = &line[colon..];
                let mut out = vec![StyledText::new(key.to_string(), style(Color::Cyan))];
                out.push(StyledText::new(rest.to_string(), style(palette.text)));
                return out;
            }
            vec![StyledText::new(line, style(palette.text))]
        })
        .collect()
}

/// Turn highlighted runs + indent into ratatui lines.
pub fn to_lines(rows: &[Vec<StyledText>], indent: &str, palette: &Palette) -> Vec<Line<'static>> {
    let _ = palette;
    rows.iter()
        .map(|runs| {
            let mut spans: Vec<Span<'static>> = Vec::new();
            if !indent.is_empty() {
                spans.push(Span::raw(indent.to_string()));
            }
            for run in runs {
                if run.text.is_empty() {
                    continue;
                }
                spans.push(Span::styled(run.text.clone(), run.style));
            }
            Line::from(spans)
        })
        .collect()
}
