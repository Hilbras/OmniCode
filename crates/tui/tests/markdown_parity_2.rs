//! Markdown renderer parity tests (part 2) against the old TUI renderer.

use omnicode_tui::markdown::render_markdown;
use omnicode_tui::theme::Palette;

fn lines_of(src: &str, width: usize) -> Vec<String> {
    let p = Palette::dark();
    render_markdown(src, width, &p)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

#[test]
fn renders_list_multi_para() {
    let src = "- first para\n\n  second para\n\n- next item";
    let expected: Vec<&str> = vec!["• first para", "", "  second para", "", "• next item"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_list_code_nested() {
    let src = "1. Item\n\n   ```ts\n   const x = 1;\n   ```\n\n2. Next";
    let expected: Vec<&str> = vec![
        "1. Item",
        "",
        "   ```ts",
        "     const x = 1;",
        "   ```",
        "",
        "2. Next",
    ];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_lazy_after_list() {
    let src = "Intro:\n- one\n- two\nAfter";
    let expected: Vec<&str> = vec!["Intro:", "• one", "• two", "  After"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_no_blank_before_list() {
    let src = "Intro:\n- one\n- two";
    let expected: Vec<&str> = vec!["Intro:", "• one", "• two"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_blank_before_list() {
    let src = "Intro:\n\n- one\n- two";
    let expected: Vec<&str> = vec!["Intro:", "", "• one", "• two"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_two_quotes() {
    let src = "> a\n\n> b";
    let expected: Vec<&str> = vec!["│ a", "", "│ b"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_code_then_text() {
    let src = "```\na\n```\ntext";
    let expected: Vec<&str> = vec!["```", "  a", "```", "", "text"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_table_then_list() {
    let src = "| a | b |\n|---|---|\n| 1 | 2 |\n- x";
    let expected: Vec<&str> = vec![
        "┌───┬───┐",
        "│ a │ b │",
        "├───┼───┤",
        "│ 1 │ 2 │",
        "└───┴───┘",
        "",
        "• x",
    ];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_url_autolink() {
    let src = "See (https://example.com/a) and https://x.dev/p.";
    let expected: Vec<&str> = vec!["See (https://example.com/a) and https://x.dev/p."];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_inline_html() {
    let src = "This is <thinking>hidden content</thinking> visible";
    let expected: Vec<&str> = vec!["This is <thinking>hidden content</thinking> visible"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_ordered_start5() {
    let src = "5. five\n6. six";
    let expected: Vec<&str> = vec!["5. five", "6. six"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_heading_then_list() {
    let src = "# H\n- a";
    let expected: Vec<&str> = vec!["H", "", "• a"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_empty_code() {
    let src = "```ts\n```";
    let expected: Vec<&str> = vec!["```ts", "", "```"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_unclosed_code() {
    let src = "```ts\nconst x = 1;";
    let expected: Vec<&str> = vec!["```ts", "  const x = 1;", "```"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn partial_closing_fence_is_stabilized() {
    assert_eq!(
        lines_of("```ts\nconst x = 1;\n``", 80),
        vec!["```ts", "  const x = 1;", "```"]
    );
    assert_eq!(lines_of("```ts\n``", 80), vec!["```ts", "", "```"]);
    assert_eq!(lines_of("````\n```", 80), vec!["```", "", "```"]);
    assert_eq!(lines_of("~~~~~\n~~~~", 80), vec!["```", "", "```"]);
    assert_eq!(
        lines_of("```md\nnot a closing fence:\n``\n```", 80),
        vec!["```md", "  not a closing fence:", "  ``", "```"]
    );
}

#[test]
fn empty_and_whitespace_only_input_renders_nothing() {
    assert!(lines_of("", 80).is_empty());
    assert!(lines_of("   \n  \n", 80).is_empty());
}

#[test]
fn assistant_message_drops_trailing_whitespace_and_uses_bullet() {
    let p = Palette::dark();
    let out = omnicode_tui::markdown::render_assistant_message("  hi  ", 80, &p);
    let t: String = out
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(t.starts_with("\n ● hi"), "{t}");
    assert!(!t.contains("  hi"), "{t}");
}

#[test]
fn trailing_blank_source_lines_produce_one_trailing_blank_like_the_old_renderer() {
    // Old marked emits a trailing `space` token for one or more blank lines
    // at the end (single-dash heading etc. excluded); our parser mirrors it.
    for src in ["# H\n\n", "a\n\n", "- a\n\n", "> q\n\n", "```\na\n```\n\n"] {
        let lines = lines_of(src, 80);
        assert_eq!(
            lines.last().map(|s| s.is_empty()),
            Some(true),
            "{src:?}: {lines:?}"
        );
        assert!(lines.len() <= 4, "at most one trailing blank: {lines:?}");
    }
    // Exactly one blank line between blocks unless the source had a blank
    // line at the end.
    assert_eq!(lines_of("# H\ntext", 80), vec!["H", "", "text"]);
    assert_eq!(lines_of("text\n\ntext", 80), vec!["text", "", "text"]);
    assert_eq!(lines_of("a\n\n\n\nb", 80), vec!["a", "", "b"]);
}
