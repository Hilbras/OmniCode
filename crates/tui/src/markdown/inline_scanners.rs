//! Code-span and link scanners for the inline parser.

pub(super) fn parse_code_span(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut n = 0usize;
    while start + n < chars.len() && chars[start + n] == '`' {
        n += 1;
    }
    let mut i = start + n;
    while i < chars.len() {
        if chars[i] == '`' {
            let mut run = 0usize;
            while i + run < chars.len() && chars[i + run] == '`' {
                run += 1;
            }
            if run == n {
                let mut content: String = chars[start + n..i].iter().collect();
                if content.len() >= 2
                    && content.starts_with(' ')
                    && content.ends_with(' ')
                    && !content.trim().is_empty()
                {
                    content = content[1..content.len() - 1].to_string();
                }
                return Some((content, i + run));
            }
            i += run;
            continue;
        }
        i += 1;
    }
    None
}

pub(super) fn parse_link(chars: &[char], start: usize) -> Option<(Vec<char>, String, usize)> {
    let mut i = start + 1;
    let mut label = Vec::new();
    let mut depth = 0usize;
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() => {
                label.push(chars[i]);
                label.push(chars[i + 1]);
                i += 2;
            }
            '[' => {
                depth += 1;
                label.push('[');
                i += 1;
            }
            ']' => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
                label.push(']');
                i += 1;
            }
            c => {
                label.push(c);
                i += 1;
            }
        }
    }
    if i >= chars.len() || chars[i] != ']' || chars.get(i + 1) != Some(&'(') {
        return None;
    }
    let mut j = i + 2;
    let mut url = String::new();
    let mut paren = 0usize;
    while j < chars.len() {
        match chars[j] {
            '(' => {
                paren += 1;
                url.push('(');
            }
            ')' => {
                if paren == 0 {
                    break;
                }
                paren -= 1;
                url.push(')');
            }
            c => url.push(c),
        }
        j += 1;
    }
    if j >= chars.len() || chars[j] != ')' {
        return None;
    }
    Some((label, url.trim().to_string(), j + 1))
}
