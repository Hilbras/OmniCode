use std::time::SystemTime;

use super::search_util::{cap_lines_bytes, timeout_secs};
use crate::contract::ToolResult;
use crate::limits::{GREP_DEFAULT_HEAD_LIMIT, SEARCH_MAX_OUTPUT_BYTES};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrepMode {
    Content,
    FilesWithMatches,
    CountMatches,
}
impl GrepMode {
    pub fn parse(value: Option<&str>) -> Result<Self, String> {
        match value {
            None | Some("content") => Ok(GrepMode::Content),
            Some("files_with_matches") => Ok(GrepMode::FilesWithMatches),
            Some("count_matches") => Ok(GrepMode::CountMatches),
            Some(other) => Err(format!(
                "output_mode must be one of content, files_with_matches, count_matches; got '{other}'"
            )),
        }
    }
}

pub struct GrepHitFile {
    pub rel: String,
    pub mtime: Option<SystemTime>,
    pub lines: Vec<String>,
    pub matching_lines: Vec<bool>,
}

pub struct RenderOptions {
    pub mode: GrepMode,
    pub offset: usize,
    pub head_limit: Option<usize>,
    pub before: usize,
    pub after: usize,
    pub line_numbers: bool,
    pub filtered: Vec<String>,
    pub timed_out: bool,
    pub output_truncated: bool,
}

impl RenderOptions {
    fn head_limit(&self) -> usize {
        self.head_limit.unwrap_or(GREP_DEFAULT_HEAD_LIMIT)
    }
}

fn format_line(rel: &str, line_no: usize, text: &str, is_match: bool, numbers: bool) -> String {
    if is_match {
        if numbers {
            format!("{rel}:{line_no}:{text}")
        } else {
            format!("{rel}:{text}")
        }
    } else if numbers {
        format!("{rel}-{line_no}-{text}")
    } else {
        format!("{rel}-{text}")
    }
}

fn content_lines(hit: &GrepHitFile, before: usize, after: usize, numbers: bool) -> Vec<String> {
    let with_context = before > 0 || after > 0;
    let count = hit.lines.len();
    let mut selected: Vec<Option<usize>> = Vec::new();
    let mut last_end: Option<usize> = None;
    for (i, &is_match) in hit.matching_lines.iter().enumerate().take(count) {
        if !is_match {
            continue;
        }
        let start = i.saturating_sub(before);
        let end = (i + after).min(count.saturating_sub(1));
        match last_end {
            None => {
                selected.extend((start..=end).map(Some));
                last_end = Some(end);
            }
            Some(prev) => {
                if start > prev + 1 {
                    if with_context {
                        selected.push(None);
                    }
                    selected.extend((start..=end).map(Some));
                    last_end = Some(end);
                } else {
                    for j in (prev + 1)..=end {
                        selected.push(Some(j));
                    }
                    if end > prev {
                        last_end = Some(end);
                    }
                }
            }
        }
    }
    selected
        .into_iter()
        .map(|slot| match slot {
            None => "--".to_string(),
            Some(j) => format_line(
                &hit.rel,
                j + 1,
                &hit.lines[j],
                hit.matching_lines[j],
                numbers,
            ),
        })
        .collect()
}

fn filtered_message(paths: &[String]) -> Option<String> {
    if paths.is_empty() {
        return None;
    }
    let shown: Vec<&str> = paths.iter().take(20).map(String::as_str).collect();
    let extra = if paths.len() > 20 {
        format!(", +{} more", paths.len() - 20)
    } else {
        String::new()
    };
    Some(format!(
        "Filtered {} sensitive file(s): {}{}",
        paths.len(),
        shown.join(", "),
        extra
    ))
}

fn partial_suffix(opts: &RenderOptions) -> &'static str {
    if opts.timed_out || opts.output_truncated {
        " of a partial result set"
    } else {
        ""
    }
}

fn messages(opts: &RenderOptions) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(line) = filtered_message(&opts.filtered) {
        out.push(line);
    }
    if opts.output_truncated {
        out.push(format!(
            "[Output truncated at {SEARCH_MAX_OUTPUT_BYTES} bytes of grep output — the result set \
             is incomplete. Narrow the pattern, path, or glob filters and re-run to recover \
             complete results.]"
        ));
    }
    if opts.timed_out {
        out.push(format!(
            "Grep timed out after {}s; partial results returned. Narrow the path, glob, or \
             pattern and retry for complete results.",
            timeout_secs()
        ));
    }
    out
}

fn empty_body(opts: &RenderOptions) -> &'static str {
    if opts.filtered.is_empty() {
        "(no matches)"
    } else {
        "No non-sensitive matches found"
    }
}

fn paginate(lines: &[String], offset: usize, head_limit: usize) -> (Vec<String>, bool) {
    let after: &[String] = if offset >= lines.len() {
        &[]
    } else {
        &lines[offset..]
    };
    if head_limit == 0 {
        return (after.to_vec(), false);
    }
    let truncated = after.len() > head_limit;
    let limited = after.iter().take(head_limit).cloned().collect();
    (limited, truncated)
}

fn pagination_notice(opts: &RenderOptions, total_lines: usize, head_limit: usize) -> String {
    format!(
        "Results truncated to {head_limit} lines (total: {total_lines}{}). Use offset={} to see more.",
        partial_suffix(opts),
        opts.offset + head_limit
    )
}

pub fn render(mut files: Vec<GrepHitFile>, opts: &RenderOptions) -> ToolResult {
    if opts.timed_out && files.is_empty() && opts.filtered.is_empty() {
        return ToolResult::err(format!(
            "Grep timed out after {}s. Try a more specific path or pattern.",
            timeout_secs()
        ));
    }
    let mode = opts.mode;
    let head_limit = opts.head_limit();
    let mut output_truncated = opts.output_truncated;
    let (header_lines, mut body_lines, truncated) = match mode {
        GrepMode::Content => {
            files.sort_by(|a, b| a.rel.cmp(&b.rel));
            let mut all = Vec::new();
            for hit in &files {
                all.extend(content_lines(
                    hit,
                    opts.before,
                    opts.after,
                    opts.line_numbers,
                ));
            }
            let (all, dropped) = cap_lines_bytes(all, SEARCH_MAX_OUTPUT_BYTES);
            output_truncated |= dropped;
            let total = all.len();
            let (limited, page_truncated) = paginate(&all, opts.offset, head_limit);
            let mut header = Vec::new();
            if page_truncated && head_limit > 0 {
                header.push(pagination_notice(opts, total, head_limit));
            }
            (header, limited, page_truncated || dropped)
        }
        GrepMode::CountMatches => {
            files.sort_by(|a, b| a.rel.cmp(&b.rel));
            let total_matches: usize = files
                .iter()
                .map(|f| f.matching_lines.iter().filter(|&&m| m).count())
                .sum();
            let total_files = files.len();
            let mut header = Vec::new();
            if total_files > 0 {
                let scope = if opts.filtered.is_empty() {
                    "total"
                } else {
                    "total non-sensitive"
                };
                let occurrences = if total_matches == 1 {
                    "occurrence"
                } else {
                    "occurrences"
                };
                let file_word = if total_files == 1 { "file" } else { "files" };
                header.push(format!(
                    "Found {total_matches} {scope} {occurrences} across {total_files} {file_word}."
                ));
            }
            let counts: Vec<String> = files
                .iter()
                .map(|f| {
                    let count = f.matching_lines.iter().filter(|&&m| m).count();
                    format!("{}:{count}", f.rel)
                })
                .collect();
            let (limited, page_truncated) = paginate(&counts, opts.offset, head_limit);
            if page_truncated && head_limit > 0 {
                header.push(pagination_notice(opts, counts.len(), head_limit));
            }
            (header, limited, page_truncated)
        }
        GrepMode::FilesWithMatches => {
            files.sort_by(|a, b| b.mtime.cmp(&a.mtime).then(a.rel.cmp(&b.rel)));
            let names: Vec<String> = files.iter().map(|f| f.rel.clone()).collect();
            let (limited, page_truncated) = paginate(&names, opts.offset, head_limit);
            let mut header = Vec::new();
            if page_truncated && head_limit > 0 {
                header.push(pagination_notice(opts, names.len(), head_limit));
            }
            (header, limited, page_truncated)
        }
    };
    if body_lines.is_empty() {
        body_lines.push(empty_body(opts).to_string());
    }
    let mut parts: Vec<String> = header_lines;
    parts.extend(body_lines);
    parts.extend(messages(opts));
    let output = parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let mut result = ToolResult::ok(output);
    result.truncated = truncated || output_truncated || opts.timed_out;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_context_groups_with_separators_and_pagination() {
        let hit = GrepHitFile {
            rel: "a.txt".into(),
            mtime: None,
            lines: vec![
                "one".into(),
                "HIT two".into(),
                "three".into(),
                "four".into(),
                "five".into(),
                "HIT six".into(),
            ],
            matching_lines: vec![false, true, false, false, false, true],
        };
        let opts = RenderOptions {
            mode: GrepMode::Content,
            offset: 0,
            head_limit: Some(4),
            before: 1,
            after: 1,
            line_numbers: true,
            filtered: vec![],
            timed_out: false,
            output_truncated: false,
        };
        let out = render(vec![hit], &opts);
        assert!(out.content.contains("a.txt-1-one"), "{}", out.content);
        assert!(out.content.contains("a.txt:2:HIT two"), "{}", out.content);
        assert!(out.content.contains("a.txt-3-three"), "{}", out.content);
        assert!(
            out.content.contains("Results truncated to 4 lines"),
            "{}",
            out.content
        );
        assert!(out.truncated);
    }

    #[test]
    fn count_and_files_modes_and_empty_copy() {
        let hit = GrepHitFile {
            rel: "b.txt".into(),
            mtime: None,
            lines: vec!["x".into(), "y".into()],
            matching_lines: vec![true, true],
        };
        let mut opts = RenderOptions {
            mode: GrepMode::CountMatches,
            offset: 0,
            head_limit: None,
            before: 0,
            after: 0,
            line_numbers: true,
            filtered: vec![],
            timed_out: false,
            output_truncated: false,
        };
        let out = render(vec![hit], &opts);
        assert!(
            out.content
                .starts_with("Found 2 total occurrences across 1 file."),
            "{}",
            out.content
        );
        assert!(out.content.contains("b.txt:2"), "{}", out.content);
        opts.mode = GrepMode::Content;
        let empty = render(vec![], &opts);
        assert_eq!(empty.content, "(no matches)");
        opts.filtered = vec![".env".into()];
        let filtered = render(vec![], &opts);
        assert!(filtered.content.contains("No non-sensitive matches found"));
        assert!(filtered.content.contains("Filtered 1 sensitive file(s)"));
    }

    #[test]
    fn timeout_and_output_truncation_warnings_are_pinned() {
        let opts = RenderOptions {
            mode: GrepMode::Content,
            offset: 0,
            head_limit: None,
            before: 0,
            after: 0,
            line_numbers: true,
            filtered: vec![],
            timed_out: true,
            output_truncated: true,
        };
        let hit = GrepHitFile {
            rel: "a.txt".into(),
            mtime: None,
            lines: vec!["hit".into()],
            matching_lines: vec![true],
        };
        let out = render(vec![hit], &opts);
        assert!(
            out.content.contains("Output truncated at 10485760 bytes"),
            "{}",
            out.content
        );
        assert!(
            out.content
                .contains("Grep timed out after 20s; partial results returned."),
            "{}",
            out.content
        );
        assert!(out.truncated);
    }
}
